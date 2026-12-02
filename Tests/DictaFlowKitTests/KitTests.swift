import Foundation
import Testing
@testable import DictaFlowKit

@Suite struct SampleBufferTests {
    @Test func appendsInOrderWithinATake() {
        let buffer = SampleBuffer()
        let take = buffer.reset(reserving: 16)
        #expect(buffer.append([1, 2], generation: take, limit: 100) == 2)
        #expect(buffer.append([3], generation: take, limit: 100) == 3)
        #expect(buffer.slice(from: 1) == [2, 3])
        #expect(buffer.close() == [1, 2, 3])
    }

    @Test func dropsLateBuffersFromAFinishedTake() {
        let buffer = SampleBuffer()
        let first = buffer.reset(reserving: 0)
        _ = buffer.close()
        #expect(buffer.append([9], generation: first, limit: 100) == nil)
        let second = buffer.reset(reserving: 0)
        #expect(buffer.append([1], generation: first, limit: 100) == nil)
        #expect(buffer.append([2], generation: second, limit: 100) == 1)
        #expect(buffer.close() == [2])
    }

    @Test func stopsAtTheLimit() {
        let buffer = SampleBuffer()
        let take = buffer.reset(reserving: 0)
        #expect(buffer.append([1, 2, 3], generation: take, limit: 4) == 3)
        #expect(buffer.append([4, 5, 6], generation: take, limit: 4) == 4)
        #expect(buffer.close() == [1, 2, 3, 4])
    }

    @Test func sliceOutOfRangeIsEmpty() {
        let buffer = SampleBuffer()
        let take = buffer.reset(reserving: 0)
        _ = buffer.append([1], generation: take, limit: 10)
        #expect(buffer.slice(from: 5).isEmpty)
        #expect(buffer.slice(from: -1).isEmpty)
    }
}

@Suite struct MeterTests {
    @Test func silenceIsZeroAndFullScaleIsCapped() {
        #expect(Recorder.meterLevel(of: []) == 0)
        #expect(Recorder.meterLevel(of: [Float](repeating: 0, count: 512)) == 0)
        #expect(Recorder.meterLevel(of: [Float](repeating: 1, count: 512)) == 1)
    }

    @Test func speechLevelSitsMidScale() {
        // −24 dBFS RMS, typical speech.
        let amplitude = Float(pow(10, -24.0 / 20))
        let level = Recorder.meterLevel(of: [Float](repeating: amplitude, count: 512))
        #expect(level > 0.5 && level < 0.75)
    }
}

@Suite struct CatalogueTests {
    @Test func everyModelHasSizesForItsWeights() {
        for spec in ModelSpec.all {
            for file in spec.requiredFiles where file.hasSuffix("weight.bin") {
                #expect((spec.sizes[file] ?? 0) > 100_000_000, "\(spec.id) \(file)")
            }
            #expect(Set(spec.requiredFiles).isSubset(of: Set(spec.files)), "\(spec.id)")
        }
    }

    @Test func idsAreUnique() {
        #expect(Set(ModelSpec.all.map(\.id)).count == ModelSpec.all.count)
        #expect(Set(ModelSpec.all.map(\.folder)).count == ModelSpec.all.count)
    }

    @Test func urlsEscapePathSegments() {
        let url = ModelSpec.multilingual.resolveURL(for: "Phonon-2.5.mlpackage/Data/com.apple.CoreML/model.mlmodel")
        #expect(url.absoluteString ==
            "https://huggingface.co/FermionResearch/Phonon-2.5-CoreML/resolve/main/Phonon-2.5.mlpackage/Data/com.apple.CoreML/model.mlmodel")
    }
}

@Suite struct WAVTests {
    @Test func headerAndLength() throws {
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("dictaflow-test-\(UUID()).wav")
        defer { try? FileManager.default.removeItem(at: url) }
        try WAVWriter.write(samples: [0, 0.5, -0.5, 2, -2], sampleRate: 16_000, to: url)
        let data = try Data(contentsOf: url)
        #expect(data.count == 44 + 5 * 2)
        #expect(String(decoding: data.prefix(4), as: UTF8.self) == "RIFF")
        // Clipped, not wrapped: +2 becomes +32767.
        let last = data.subdata(in: 50..<52).withUnsafeBytes { $0.load(as: Int16.self) }
        #expect(last == 32_767)
    }
}

@Suite struct ErrorTextTests {
    @Test func messagesAreGerman() {
        #expect(ModelStoreError.cancelled.errorDescription == "Download abgebrochen.")
        #expect(RecorderError.permissionDenied.errorDescription?.contains("Mikrofon") == true)
        let disk = ModelStoreError.diskFull(needed: 500_000_000, free: 100_000_000).errorDescription ?? ""
        #expect(disk.contains("Speicherplatz"))
    }
}
