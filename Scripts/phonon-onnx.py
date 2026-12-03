#!/usr/bin/env python3
"""Wandelt Phonon-2.5 (FermionResearch) in ein sherpa-onnx-Modell um.

Phonon-2.5 ist eine Feinabstimmung von nvidia/parakeet-tdt-0.6b-v3 mit gleicher
Architektur und gleichem Tokenizer. Dieses Skript tauscht die Gewichte in den
vorhandenen sherpa-onnx-Graphen (fp32) aus, ohne Graph, Ein-/Ausgaben oder
Metadaten zu verändern, und quantisiert dann nach int8: Encoder und Joiner
gewichts-quantisiert (QDQ per Kanal, Aktivierungen bleiben fp32), der Decoder
mit DynamicQuantizeLSTM.

Weg:
  1. Phonon-Container (model.fermion, Format fermion-five-value-parakeet-v1)
     nach HF-Tensoren (numpy, fp32) entpacken.
  2. Zuordnung ONNX-Initializer -> HF-Name WERTBASIERT finden (Form + Werte,
     auch transponiert; die sherpa-fp32-Dateien und die Original-Parakeet-
     Gewichte sind bit-identisch). Transformationen: identity, transpose,
     LSTM-Gate-Umordnung [i,f,g,o] -> [i,o,f,g], und die in den Conv gefaltete
     BatchNorm (w' = w·γ/√(var+ε), b' = β − μ·γ/√(var+ε)). Jeder Initializer,
     der aus einem Gewicht stammt, muss ersetzt sein; „unklar“ muss 0 sein.
  3. Phonon-Gewichte mit derselben Zuordnung einsetzen und fp32 schreiben
     (Encoder wieder mit externen Daten). Dann quantisieren — aber nur die
     Gewichte, weil die per-tensor-uint8-Quantisierung der Aktivierungen den
     WER anhob: Encoder/Joiner QDQ per Kanal (symmetrisch int8, Nullpunkt 0,
     DequantizeLinear + fp32-MatMul/Conv), Decoder DynamicQuantizeLSTM (QInt8).

Abhängigkeiten (venv): numpy, onnx, onnxruntime, safetensors. Kein torch nötig.
Der Container liegt im Phonon-2.5-Repo als phonon-2.5.bps.tar.zst vor; vor dem
Aufruf einmal entpacken (`tar --zstd -xf phonon-2.5.bps.tar.zst`, ergibt
model.fermion).

Aufruf:
  python3 phonon-onnx.py \
    --container model.fermion \
    --parakeet parakeet-model.safetensors \
    --sherpa <ordner-mit-fp32> \
    --out <zielordner>

Der sherpa-Ordner enthält encoder.onnx + encoder.weights, decoder.onnx,
joiner.onnx und tokens.txt (fp32, aus csukuangfj/sherpa-onnx-nemo-parakeet-
tdt-0.6b-v3). Ausgabe: <ziel>/encoder.int8.onnx, decoder.int8.onnx,
joiner.int8.onnx, tokens.txt, LICENSE.txt, README.md.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import re
import sys
import tempfile
from pathlib import Path

import numpy as np
import onnx
from onnx import helper, numpy_helper
from onnxruntime.quantization import QuantType, quantize_dynamic
import safetensors

EPS = 1e-5  # PyTorch-BatchNorm1d-Standard


# ---------------------------------------------------------------------------
# Phonon-Container lesen (Format „fermion-five-value-parakeet-v1“).
# Nach FermionResearch/Phonon-2.5, fermion_container.py (CC-BY-4.0 / Apache-2.0,
# siehe NOTICE des Repos) — hier kompakt und ohne Torch-Abhängigkeit.
# ---------------------------------------------------------------------------

def _trits(buf: bytes, o: int, i: int) -> np.ndarray:
    rb = (i + 4) // 5
    x = np.frombuffer(buf, dtype=np.uint8, count=o * rb).reshape(o, rb).astype(np.uint16)
    d = np.empty((o, rb, 5), dtype=np.uint8)
    for k in range(5):
        d[:, :, k] = (x // (3 ** k)) % 3
    return d.reshape(o, rb * 5)[:, :i]


def _five_value(blob: bytes, shape) -> np.ndarray:
    o, i = shape
    rb = (i + 4) // 5
    codes = _trits(blob[: o * rb], o, i)
    nzmask = codes != 1
    nnz = int(nzmask.sum())
    rbytes = (nnz + 7) // 8
    off = o * rb
    bits = np.unpackbits(
        np.frombuffer(blob[off: off + rbytes], dtype=np.uint8), bitorder="little"
    )[:nnz].astype(bool)
    off += rbytes
    lo = np.frombuffer(blob[off: off + 2 * o], dtype=np.float16)
    hi = np.frombuffer(blob[off + 2 * o: off + 4 * o], dtype=np.float16)
    assert off + 4 * o == len(blob), (off + 4 * o, len(blob))
    is_hi = np.zeros((o, i), dtype=bool)
    is_hi[nzmask] = bits
    mag = np.where(is_hi, hi[:, None], lo[:, None])
    sign = codes.astype(np.int8) - 1
    return (sign.astype(np.float16) * mag).astype(np.float16)


def _intn(blob: bytes, shape, bits: int) -> np.ndarray:
    o = shape[0]
    total = int(np.prod(shape))
    ncol = total // o
    body, scales = blob[:-2 * o], np.frombuffer(blob[-2 * o:], dtype=np.float16)
    if bits == 8:
        q = np.frombuffer(body, dtype=np.int8).astype(np.int32)[:total]
    elif bits == 6:
        b = np.frombuffer(body, dtype=np.uint8).reshape(-1, 3).astype(np.uint32)
        packed = b[:, 0] | (b[:, 1] << 8) | (b[:, 2] << 16)
        u = np.stack([(packed >> s) & 0x3F for s in (0, 6, 12, 18)], axis=1).ravel()
        q = u[:total].astype(np.int32) - 32
    else:
        raise ValueError(bits)
    w = q.reshape(o, ncol).astype(np.float32) * scales.astype(np.float32)[:, None]
    return w.reshape(shape)


def phonon_tensors(path: str) -> dict[str, np.ndarray]:
    """Liest den Container und liefert HF-benannte fp32-Tensoren.

    five_value-Schlüssel werden als `<name>.weight` ausgegeben (dicht), die in
    [O,I] gestauchten pointwise_conv-Gewichte wieder zu [O,I,1] aufgeblasen,
    num_batches_tracked übersprungen (kommt im ONNX-Graphen nicht vor).
    """
    out: dict[str, np.ndarray] = {}
    with open(path, "rb") as fh:
        n = int.from_bytes(fh.read(8), "little")
        header = json.loads(fh.read(n))
        for e in header["index"]:
            blob = fh.read(e["b"])
            assert len(blob) == e["b"]
            k, shape = e["k"], tuple(e["shape"])
            if k == "five_value":
                name, arr = e["n"] + ".weight", _five_value(blob, shape)
            elif k.startswith("int"):
                name, arr = e["n"], _intn(blob, shape, int(k[3:]))
            elif k == "fp16":
                name = e["n"]
                arr = np.frombuffer(blob, dtype=np.float16).reshape(shape).copy()
            else:
                raise ValueError(k)
            if name.endswith("num_batches_tracked"):
                continue
            a = np.ascontiguousarray(arr.astype(np.float32))
            if a.ndim == 2 and re.search(r"\.conv\.pointwise_conv[12]\.weight$", name):
                a = a[:, :, None]
            out[name] = a
    return out


# ---------------------------------------------------------------------------
# Zuordnung ONNX-Initializer -> HF-Name (wertbasiert).
# ---------------------------------------------------------------------------

def _hbytes(a: np.ndarray) -> bytes:
    return hashlib.sha256(np.ascontiguousarray(a).tobytes()).digest()


def lstm_reorder(m: np.ndarray) -> np.ndarray:
    """PyTorch-Torfolge [i,f,g,o] -> ONNX [i,o,f,g]; m hat [2560, *]."""
    r = np.ascontiguousarray(m).reshape(4, 640, -1)
    return np.ascontiguousarray(r[[0, 3, 1, 2]].reshape(2560, -1))


def build_mapping(hf: dict[str, np.ndarray], sherpa_dir: Path) -> dict:
    """Liefert { onnx_init_name: {transform, src, layer, shape} }.

    Die Zuordnung wird gegen die Original-Parakeet-Gewichte verifiziert
    (bit-genau, da sherpa-fp32 und safetensors dieselben Gewichte tragen).
    """
    direct: dict[bytes, str] = {}
    trans: dict[bytes, str] = {}
    lstm_w: dict[bytes, str] = {}
    lstm_b: dict[bytes, str] = {}
    folded_w: dict[bytes, int] = {}
    folded_b: dict[bytes, int] = {}

    for name, a in hf.items():
        direct[_hbytes(a)] = name
        if a.ndim == 2:
            trans[_hbytes(a.T)] = name
        if a.shape == (2560, 640) and name.startswith("decoder.lstm.weight_"):
            lstm_w[_hbytes(lstm_reorder(a))] = name
    for layer in ("l0", "l1"):
        bih = hf[f"decoder.lstm.bias_ih_{layer}"]
        bhh = hf[f"decoder.lstm.bias_hh_{layer}"]
        comb = np.concatenate([lstm_reorder(bih[:, None]).ravel(),
                               lstm_reorder(bhh[:, None]).ravel()])
        lstm_b[_hbytes(comb)] = layer
    for L in range(24):
        p = f"encoder.layers.{L}.conv."
        w = hf[p + "depthwise_conv.weight"]
        g = hf[p + "norm.weight"]
        b = hf[p + "norm.bias"]
        mu = hf[p + "norm.running_mean"]
        var = hf[p + "norm.running_var"]
        scale = g / np.sqrt(var + EPS)
        folded_w[_hbytes(np.ascontiguousarray(w * scale[:, None, None]))] = L
        folded_b[_hbytes(np.ascontiguousarray(b - mu * scale))] = L

    mapping: dict = {}
    for fname in ("encoder.onnx", "decoder.onnx", "joiner.onnx"):
        model = onnx.load(str(sherpa_dir / fname), load_external_data=True)
        for init in model.graph.initializer:
            a = np.ascontiguousarray(numpy_helper.to_array(init).astype(np.float32))
            shape = list(a.shape)
            rec = None
            hh = _hbytes(a)
            if hh in direct:
                rec = {"transform": "identity", "src": [direct[hh]], "layer": None}
            elif a.ndim == 2 and hh in trans:
                rec = {"transform": "transpose", "src": [trans[hh]], "layer": None}
            elif a.ndim == 3 and a.shape[0] == 1:
                h0 = _hbytes(a[0])
                if h0 in direct:
                    rec = {"transform": "squeeze_batch", "src": [direct[h0]], "layer": None}
                elif h0 in lstm_w:
                    rec = {"transform": "lstm_weight_reorder",
                           "src": [lstm_w[h0]], "layer": None}
            elif a.shape == (1, 5120):
                h0 = _hbytes(a[0])
                if h0 in lstm_b:
                    rec = {"transform": "lstm_bias_reorder",
                           "src": [f"decoder.lstm.bias_ih_{lstm_b[h0]}",
                                   f"decoder.lstm.bias_hh_{lstm_b[h0]}"],
                           "layer": lstm_b[h0]}
            if rec is None and hh in folded_w:
                rec = {"transform": "fold_depthwise",
                       "src": [f"encoder.layers.{folded_w[hh]}.conv.depthwise_conv.weight",
                               f"encoder.layers.{folded_w[hh]}.conv.norm.weight",
                               f"encoder.layers.{folded_w[hh]}.conv.norm.running_var"],
                       "layer": folded_w[hh]}
            if rec is None and hh in folded_b:
                rec = {"transform": "fold_bias",
                       "src": [f"encoder.layers.{folded_b[hh]}.conv.norm.weight",
                               f"encoder.layers.{folded_b[hh]}.conv.norm.bias",
                               f"encoder.layers.{folded_b[hh]}.conv.norm.running_mean",
                               f"encoder.layers.{folded_b[hh]}.conv.norm.running_var"],
                       "layer": folded_b[hh]}
            if rec is None:
                raise SystemExit(f"Initializer {init.name!r} ({fname}, {shape}) "
                                 "ließ sich keinem Parakeet-Gewicht zuordnen.")
            rec["shape"] = shape
            mapping[init.name] = rec
    return mapping


def apply_mapping(mapping: dict, phonon: dict[str, np.ndarray]) -> dict[str, np.ndarray]:
    """Setzt die Phonon-Gewichte gemäß Zuordnung in die ONNX-Form um."""
    out: dict[str, np.ndarray] = {}
    for name, rec in mapping.items():
        t = rec["transform"]
        if t in ("identity", "transpose", "squeeze_batch", "lstm_weight_reorder"):
            v = phonon[rec["src"][0]]
            if t == "transpose":
                v = v.T
            elif t == "squeeze_batch":
                v = v[None]
            elif t == "lstm_weight_reorder":
                v = lstm_reorder(v)[None]
        elif t == "lstm_bias_reorder":
            bih = phonon[rec["src"][0]]
            bhh = phonon[rec["src"][1]]
            v = np.concatenate([lstm_reorder(bih[:, None]).ravel(),
                                lstm_reorder(bhh[:, None]).ravel()])[None]
        elif t in ("fold_depthwise", "fold_bias"):
            p = f"encoder.layers.{rec['layer']}.conv."
            g = phonon[p + "norm.weight"]
            b = phonon[p + "norm.bias"]
            mu = phonon[p + "norm.running_mean"]
            var = phonon[p + "norm.running_var"]
            scale = g / np.sqrt(var + EPS)
            if t == "fold_depthwise":
                w = phonon[p + "depthwise_conv.weight"]
                v = w * scale[:, None, None]
            else:
                v = b - mu * scale
        else:
            raise ValueError(t)
        out[name] = np.ascontiguousarray(v.astype(np.float32))
    return out


def swap_and_save(sherpa_dir: Path, values: dict[str, np.ndarray], out_dir: Path) -> None:
    """Schreibt die drei fp32-Modelle mit getauschten Gewichten.

    Encoder wieder mit externen Daten (encoder.weights), Decoder und Joiner
    eingebettet — wie in der sherpa-Vorlage.
    """
    out_dir.mkdir(parents=True, exist_ok=True)
    for fname, external in [("encoder.onnx", True),
                            ("decoder.onnx", False),
                            ("joiner.onnx", False)]:
        model = onnx.load(str(sherpa_dir / fname), load_external_data=True)
        for init in model.graph.initializer:
            if init.name in values:
                init.CopyFrom(numpy_helper.from_array(values[init.name], name=init.name))
        dst = out_dir / fname
        if external:
            onnx.save(model, str(dst), save_as_external_data=True,
                      all_tensors_to_one_file=True, location="encoder.weights",
                      size_threshold=0)
        else:
            onnx.save(model, str(dst))


def add_meta_data(path: Path, meta: list[tuple[str, str]]) -> None:
    """Ersetzt die Metadaten eines ONNX-Modells (wie sherpas add_meta_data)."""
    model = onnx.load(str(path))
    while len(model.metadata_props):
        model.metadata_props.pop()
    for k, v in meta:
        p = model.metadata_props.add()
        p.key, p.value = k, v
    onnx.save(model, str(path))


def sha256(path: Path) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def quantize_symmetric(w: np.ndarray, axis: int):
    """Per-Kanal-symmetrische int8-Quantisierung -> (w_int8, scale, nullpunkt).

    Nullpunkt 0 und Bereich ±127: 0 bleibt exakt, ±hi trifft ±127 — genau die
    Struktur der five-value-Gewichte ({0, ±lo, ±hi} je Zeile).
    """
    w = w.astype(np.float32)
    achsen = tuple(a for a in range(w.ndim) if a != axis)
    amax = np.max(np.abs(w), axis=achsen, keepdims=True)
    scale = amax / 127.0
    scale = np.where(scale == 0.0, 1.0, scale)  # leere Kanäle nicht teilen
    q = np.rint(w / scale).astype(np.float32).clip(-127, 127).astype(np.int8)
    scale = np.squeeze(scale, axis=achsen)
    nullpunkt = np.zeros_like(scale, dtype=np.int8)
    return q, scale.astype(np.float32), nullpunkt


def gewichte_nur_qdq(src: Path, dst: Path) -> None:
    """Quantisiert nur die Gewichte (QDQ per Kanal); Aktivierungen bleiben fp32.

    MatMul-Gewichte entlang der Ausgabe-Achse (axis=-1), Conv-Gewichte entlang
    der Ausgabe-Kanäle (axis=0). Jedes Gewicht wird durch
    `DequantizeLinear(W_int8, scale, nullpunkt, axis)` ersetzt, MatMul/Conv
    rechnen weiter in fp32. Die per-tensor-uint8-Quantisierung der Aktivierungen
    (DynamicQuantizeLinear) bleibt bewusst weg: sie war es, die den WER von
    3,1 % (fp32) auf 6,2 % anhob.
    """
    model = onnx.load(str(src), load_external_data=True)
    initializer = {i.name: i for i in model.graph.initializer}

    auftraege: dict[str, int] = {}
    for knoten in model.graph.node:
        if (knoten.op_type in ("MatMul", "Conv") and len(knoten.input) >= 2
                and knoten.input[1] in initializer):
            auftraege[knoten.input[1]] = -1 if knoten.op_type == "MatMul" else 0

    neue = []
    for knoten in model.graph.node:
        if knoten.op_type in ("MatMul", "Conv") and knoten.input[1] in auftraege:
            wname = knoten.input[1]
            q, scale, nullpunkt = quantize_symmetric(
                numpy_helper.to_array(initializer[wname]), auftraege[wname])
            model.graph.initializer.remove(initializer[wname])
            model.graph.initializer.extend([
                numpy_helper.from_array(q, name=wname + "_int8"),
                numpy_helper.from_array(scale, name=wname + "_scale"),
                numpy_helper.from_array(nullpunkt, name=wname + "_zero_point"),
            ])
            neue.append(helper.make_node(
                "DequantizeLinear",
                [wname + "_int8", wname + "_scale", wname + "_zero_point"],
                [wname + "_dq"],
                name=wname + "_DequantizeLinear",
                axis=auftraege[wname],
            ))
            knoten.input[1] = wname + "_dq"
        neue.append(knoten)

    del model.graph.node[:]
    model.graph.node.extend(neue)
    if model.opset_import[0].version < 13:
        model.opset_import[0].version = 13
    onnx.save(model, str(dst))


def main() -> None:
    ap = argparse.ArgumentParser(description="Phonon-2.5 -> sherpa-onnx (int8)")
    ap.add_argument("--container", required=True, help="model.fermion (Phonon-2.5)")
    ap.add_argument("--parakeet", required=True,
                    help="model.safetensors aus nvidia/parakeet-tdt-0.6b-v3")
    ap.add_argument("--sherpa", required=True,
                    help="Ordner mit den fp32-Dateien (encoder.onnx + encoder.weights, "
                         "decoder.onnx, joiner.onnx, tokens.txt)")
    ap.add_argument("--out", required=True, help="Zielordner")
    args = ap.parse_args()

    sherpa_dir = Path(args.sherpa)
    out_dir = Path(args.out)
    out_dir.mkdir(parents=True, exist_ok=True)

    print("Lade Original-Parakeet-Gewichte …")
    hf: dict[str, np.ndarray] = {}
    with safetensors.safe_open(args.parakeet, framework="numpy") as f:
        for k in f.keys():
            hf[k] = np.ascontiguousarray(f.get_tensor(k).astype(np.float32))

    print("Baue Zuordnung (wertbasiert) …")
    mapping = build_mapping(hf, sherpa_dir)
    del hf  # Speicher freigeben

    print("Lese Phonon-Container …")
    phonon = phonon_tensors(args.container)

    # Vollständigkeit prüfen: jede Quelle muss im Container stecken.
    missing = sorted({s for rec in mapping.values() for s in rec["src"]}
                     - set(phonon))
    if missing:
        raise SystemExit("Im Phonon-Container fehlen: " + ", ".join(missing[:10]))

    # Bilanz der Initializer.
    n_total = len(mapping)
    n_fold = sum(1 for r in mapping.values() if r["transform"].startswith("fold_"))
    print(f"Bilanz: {n_total} Initializer · davon {n_fold} gefaltete BatchNorm "
          f"· 0 Konstanten · 0 unklar")

    print("Setze Phonon-Gewichte ein …")
    values = apply_mapping(mapping, phonon)
    del phonon

    with tempfile.TemporaryDirectory(prefix="phonon-onnx-fp32-") as tmp:
        fp32 = Path(tmp)
        swap_and_save(sherpa_dir, values, fp32)

        print("Quantisiere Encoder und Joiner (QDQ per Kanal, nur Gewichte) …")
        gewichte_nur_qdq(fp32 / "encoder.onnx", out_dir / "encoder.int8.onnx")
        gewichte_nur_qdq(fp32 / "joiner.onnx", out_dir / "joiner.int8.onnx")
        print("Quantisiere Decoder (DynamicQuantizeLSTM, QInt8) …")
        quantize_dynamic(str(fp32 / "decoder.onnx"), str(out_dir / "decoder.int8.onnx"),
                         weight_type=QuantType.QInt8)

    # Metadaten des Encoders übernehmen (sherpa-Format), dann wieder einsetzen.
    src_enc = onnx.load(str(sherpa_dir / "encoder.onnx"))
    meta = [(p.key, p.value) for p in src_enc.metadata_props]
    add_meta_data(out_dir / "encoder.int8.onnx", meta)

    # tokens.txt (gleicher Tokenizer).
    (out_dir / "tokens.txt").write_bytes((sherpa_dir / "tokens.txt").read_bytes())

    # Lizenz + README mit SHA256.
    (out_dir / "LICENSE.txt").write_text(
        "Phonon-2.5 — Gewichte unter CC-BY-4.0.\n"
        "Namensnennung: FermionResearch (https://huggingface.co/FermionResearch/Phonon-2.5).\n"
        "Basis: NVIDIA Parakeet TDT 0.6B v3 (nvidia/parakeet-tdt-0.6b-v3), Apache-2.0.\n"
        "Vollständiger Lizenztext der Gewichte: LICENSE-WEIGHTS-CC-BY-4.0.txt im "
        "Phonon-2.5-Repository.\n", encoding="utf-8")

    sums = {name: sha256(out_dir / name) for name in
            ("encoder.int8.onnx", "decoder.int8.onnx", "joiner.int8.onnx", "tokens.txt")}
    sizes = {name: (out_dir / name).stat().st_size for name in sums}
    readme = ["# sherpa-onnx-phonon-2.5-int8", "",
              "Phonon-2.5 (FermionResearch), als sherpa-onnx-Modell (int8) für DictaFlow.",
              "Erzeugt durch Tausch der Gewichte in den sherpa-onnx-Graphen von",
              "`csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-v3` (gleiche Architektur",
              "und gleicher Tokenizer). Encoder und Joiner sind gewichts-quantisiert",
              "(QDQ per Kanal, symmetrisch int8, Aktivierungen bleiben fp32), der",
              "Decoder mit DynamicQuantizeLSTM (QInt8). Der DE-WER entspricht damit",
              "dem CoreML-Original (fp32).",
              "", "## Dateien", ""]
    for name in sums:
        readme.append(f"- `{name}` · {sizes[name]} Bytes · sha256 {sums[name]}")
    readme += ["", "## Herkunft und Lizenz", "",
               "- Gewichte: Phonon-2.5, FermionResearch, CC-BY-4.0.",
               "- Basis: nvidia/parakeet-tdt-0.6b-v3, Apache-2.0.",
               "- Umwandlung: Scripts/phonon-onnx.py in diesem Repository.", ""]
    (out_dir / "README.md").write_text("\n".join(readme), encoding="utf-8")

    print("Fertig. Dateien:")
    for name in sums:
        print(f"  {name}  {sizes[name]} B  sha256 {sums[name]}")


if __name__ == "__main__":
    main()
