import CoreML
import Foundation
import Herder
@preconcurrency import WhisperKit

/// The composer shares one local model across windows.
@MainActor
enum ComposerWhisper {
    private static var model: WhisperKit?
    private static var loading: Task<Void, Error>?
    private static var decoding: (id: UUID, task: Task<String, Error>)?

    private static let cache = URL.cachesDirectory.appending(path: "herder/whisperkit")
    private static let variant = "openai_whisper-large-v3-v20240930_turbo_632MB"
    private static let folder = cache.appending(path: "models/argmaxinc/whisperkit-coreml/\(variant)")
    private static let ready = cache.appending(path: "turbo-ready")

    static var installed: Bool {
        FileManager.default.fileExists(atPath: ready.path) &&
            FileManager.default.fileExists(atPath: folder.path)
    }

    static var diskBytes: Int64 {
        bytes(in: cache)
    }

    nonisolated static func bytes(in directory: URL) -> Int64 {
        let keys: Set<URLResourceKey> = [.isRegularFileKey, .totalFileAllocatedSizeKey, .fileSizeKey]
        guard let files = FileManager.default.enumerator(at: directory, includingPropertiesForKeys: Array(keys)) else { return 0 }
        var bytes: Int64 = 0
        for case let file as URL in files {
            guard let values = try? file.resourceValues(forKeys: keys), values.isRegularFile == true else { continue }
            bytes += Int64(values.totalFileAllocatedSize ?? values.fileSize ?? 0)
        }
        return bytes
    }

    static func removeDownload() throws {
        guard loading == nil, decoding == nil, !Dictation.isActive else {
            throw HerderError.Local(detail: "Finish dictation or wait for the download before deleting the model.")
        }
        model = nil
        if FileManager.default.fileExists(atPath: cache.path) {
            try FileManager.default.removeItem(at: cache)
        }
    }

    static func prepare(downloadIfMissing: Bool = false, progress: (@Sendable (Progress) -> Void)? = nil) async throws {
        if model != nil, installed { return }
        if let loading { return try await loading.value }
        guard installed || downloadIfMissing else {
            throw HerderError.Local(detail: "Download the Whisper model in Dictation Settings first.")
        }
        let task = Task {
            let wasInstalled = installed
            let downloaded = wasInstalled ? folder : try await WhisperKit.download(
                variant: variant, downloadBase: cache, progressCallback: progress)
            do {
                model = try await WhisperKit(WhisperKitConfig(
                    downloadBase: cache, modelFolder: downloaded.path, tokenizerFolder: cache,
                    verbose: false, prewarm: false, load: true, download: false))
                try Data().write(to: ready, options: .atomic)
            } catch {
                model = nil
                if wasInstalled { try? FileManager.default.removeItem(at: ready) }
                throw error
            }
        }
        loading = task
        defer { loading = nil }
        try await task.value
    }

    /// WhisperKit’s convenience detector returns just the winning token. Restrict the language
    /// decoder’s sampler itself so an unselected language cannot win.
    struct LanguageSampler: TokenSampling {
        let allowedTokens: Set<Int>

        func update(tokens: [Int], logits: MLMultiArray, logProbs: [Float]) async -> SamplingResult {
            let ranked = allowedTokens.filter { $0 >= 0 && $0 < logits.count }.max { first, second in
                let left = logits[first].floatValue
                let right = logits[second].floatValue
                return left == right ? first > second : left < right
            }
            guard let ranked else { return finalize(tokens: tokens, logProbs: logProbs) }
            // The token choice is all the caller uses.
            return SamplingResult(tokens: tokens + [ranked], logProbs: logProbs + [0], completed: true)
        }

        func finalize(tokens: [Int], logProbs: [Float]) -> SamplingResult {
            SamplingResult(tokens: tokens, logProbs: logProbs, completed: true)
        }
    }

    private static func detectLanguage(_ samples: [Float], among languages: Set<String>, model: WhisperKit) async throws -> String {
        guard let tokenizer = model.tokenizer else {
            throw HerderError.Local(detail: "Whisper could not load its language tokenizer.")
        }
        let allowed = Set(languages.compactMap { tokenizer.convertTokenToId("<|\($0)|>") })
            .intersection(tokenizer.allLanguageTokens)
        guard !allowed.isEmpty, let audio = model.audioProcessor.padOrTrim(
            fromArray: samples, startAt: 0, toLength: model.featureExtractor.windowSamples ?? Constants.defaultWindowSamples
        ), let mel = try await model.featureExtractor.logMelSpectrogram(fromAudio: audio),
            let features = try await model.audioEncoder.encodeFeatures(mel) else {
            throw HerderError.Local(detail: "Whisper could not identify a selected language.")
        }
        let input = try model.textDecoder.prepareDecoderInputs(withPrompt: [tokenizer.specialTokens.startOfTranscriptToken])
        let result = try await model.textDecoder.detectLanguage(
            from: features, using: input, sampler: LanguageSampler(allowedTokens: allowed),
            options: DecodingOptions(), temperature: 0
        )
        guard languages.contains(result.language) else {
            throw HerderError.Local(detail: "Whisper could not identify a selected language.")
        }
        return result.language
    }

    static func options(language: String?) -> DecodingOptions {
        DecodingOptions(task: .transcribe, language: language, detectLanguage: language == nil,
                        skipSpecialTokens: true, withoutTimestamps: true, suppressBlank: true,
                        concurrentWorkerCount: 1, chunkingStrategy: .vad)
    }

    static func transcribe(_ samples: [Float], language: String?, preferred: Set<String> = []) async throws -> String {
        try Task.checkCancellation()
        guard let model else {
            throw HerderError.Local(detail: "Load the Whisper model before transcribing.")
        }
        let id = UUID()
        let previous = decoding?.task
        let task = Task {
            _ = await previous?.result
            try Task.checkCancellation()
            var language = language
            if language == nil, !preferred.isEmpty {
                if preferred.count == 1 {
                    language = preferred.first
                } else {
                    language = try await detectLanguage(samples, among: preferred, model: model)
                }
            }
            try Task.checkCancellation()
            let results = try await model.transcribe(audioArray: samples, decodeOptions: options(language: language))
            return results.map { $0.text.trimmingCharacters(in: .whitespacesAndNewlines) }
                .filter { !$0.isEmpty }.joined(separator: " ")
        }
        decoding = (id, task)
        defer { if decoding?.id == id { decoding = nil } }
        return try await withTaskCancellationHandler {
            try await task.value
        } onCancel: {
            task.cancel()
        }
    }
}
