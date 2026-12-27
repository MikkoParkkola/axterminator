// Speech to text with SpeechAnalyzer (macOS 26+), which has no Objective-C API.
// Runs on the Mac itself; only a missing language model is downloaded, by macOS.

import AVFoundation
import Foundation
import Speech

/// Shared by the waiting caller and the task, so a late result has a place to go.
private final class Job: @unchecked Sendable {
    private let lock = NSLock()
    private let done = DispatchSemaphore(value: 0)
    private var result: (code: Int32, text: String)?
    private var installing = false
    private var abandoned = false

    func finish(_ code: Int32, _ text: String) {
        lock.withLock { result = (code, text) }
        done.signal()
    }

    /// False when the caller gave up: then nothing may be downloaded any more.
    func startInstalling() -> Bool {
        lock.withLock {
            installing = !abandoned
            return installing
        }
    }

    func endInstalling() { lock.withLock { installing = false } }

    /// The caller gave up and has deleted the file.
    var isAbandoned: Bool { lock.withLock { abandoned } }

    func wait(seconds: Double) -> (result: (code: Int32, text: String)?, installing: Bool) {
        _ = done.wait(timeout: .now() + seconds)
        return lock.withLock {
            abandoned = result == nil
            return (result: result, installing: installing)
        }
    }
}

private let ok: Int32 = 0
private let notSupported: Int32 = 1
private let failed: Int32 = 2

/// Transcribes the file at `path`. Returns 0 with the text, 1 when this Mac or
/// language has no such recogniser, 2 with a reason. Free `out` with `axt_speech_free`.
@_cdecl("axt_speech_transcribe")
public func axtSpeechTranscribe(
    _ path: UnsafePointer<CChar>, _ locale: UnsafePointer<CChar>, _ seconds: Double,
    _ out: UnsafeMutablePointer<UnsafeMutablePointer<CChar>?>
) -> Int32 {
    guard #available(macOS 26, *) else { return notSupported }
    let url = URL(fileURLWithPath: String(cString: path))
    let wanted = Locale(identifier: String(cString: locale))
    let job = Job()
    let task = Task.detached {
        do {
            if let text = try await transcribe(url, wanted, job) {
                job.finish(ok, text)
            } else {
                job.finish(notSupported, "")
            }
        } catch {
            job.finish(failed, error.localizedDescription)
        }
    }

    let (result, installing) = job.wait(seconds: seconds)
    if let result {
        if result.code != notSupported { out.pointee = strdup(result.text) }
        return result.code
    }
    if installing {
        // The download goes on; the next call finds the model.
        out.pointee = strdup("macOS is still downloading the speech model for \(wanted.identifier); try again in a minute")
    } else {
        task.cancel()
        out.pointee = strdup("speech recognition took longer than \(Int(seconds)) seconds")
    }
    return failed
}

@_cdecl("axt_speech_free")
public func axtSpeechFree(_ text: UnsafeMutablePointer<CChar>?) { free(text) }

@available(macOS 26, *)
private func transcribe(_ url: URL, _ wanted: Locale, _ job: Job) async throws -> String? {
    if SpeechTranscriber.isAvailable,
        let locale = await SpeechTranscriber.supportedLocale(equivalentTo: wanted)
    {
        let module = SpeechTranscriber(locale: locale, preset: .transcription)
        async let text = module.results.reduce(into: "") { $0 += String($1.text.characters) }
        try await analyze(url, module, job)
        return try await text
    }
    if let locale = await DictationTranscriber.supportedLocale(equivalentTo: wanted) {
        let module = DictationTranscriber(locale: locale, preset: .longDictation)
        async let text = module.results.reduce(into: "") { $0 += String($1.text.characters) }
        try await analyze(url, module, job)
        return try await text
    }
    return nil
}

@available(macOS 26, *)
private func analyze(_ url: URL, _ module: any SpeechModule, _ job: Job) async throws {
    if let request = try await AssetInventory.assetInstallationRequest(supporting: [module]) {
        guard job.startInstalling() else { throw CancellationError() }
        try await request.downloadAndInstall()
        job.endInstalling()
        if job.isAbandoned { throw CancellationError() }
    }
    let analyzer = SpeechAnalyzer(modules: [module])
    if let end = try await analyzer.analyzeSequence(from: AVAudioFile(forReading: url)) {
        try await analyzer.finalizeAndFinish(through: end)
    } else {
        await analyzer.cancelAndFinishNow()
    }
}
