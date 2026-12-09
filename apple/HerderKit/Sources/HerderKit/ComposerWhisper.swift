import Foundation
@preconcurrency import WhisperKit

/// The composer shares one local model across windows.
@MainActor
enum ComposerWhisper {
    private static var model: WhisperKit?
    private static var loading: Task<Void, Error>?
    private static var decoding: (id: UUID, task: Task<String, Error>)?

    static func prepare() async throws {
        if model != nil { return }
        if let loading { return try await loading.value }
        let task = Task {
            let cache = URL.cachesDirectory.appending(path: "herder/whisperkit")
            let variant = "openai_whisper-large-v3-v20240930_turbo_632MB"
            let folder = cache.appending(path: "models/argmaxinc/whisperkit-coreml/\(variant)")
            let ready = cache.appending(path: "turbo-ready")
            let installed = FileManager.default.fileExists(atPath: ready.path)
            let downloaded = installed ? folder : try await WhisperKit.download(variant: variant, downloadBase: cache)
            do {
                model = try await WhisperKit(WhisperKitConfig(
                    downloadBase: cache, modelFolder: downloaded.path, tokenizerFolder: cache,
                    verbose: false, prewarm: false, load: true, download: false))
                try? Data().write(to: ready, options: .atomic)
            } catch {
                if installed { try? FileManager.default.removeItem(at: ready) }
                throw error
            }
        }
        loading = task
        defer { loading = nil }
        try await task.value
    }

    static func options(language: String?) -> DecodingOptions {
        DecodingOptions(task: .transcribe, language: language, detectLanguage: language == nil,
                        skipSpecialTokens: true, withoutTimestamps: true, suppressBlank: true,
                        concurrentWorkerCount: 1, chunkingStrategy: .vad)
    }

    static func transcribe(_ samples: [Float], language: String?) async throws -> String {
        try Task.checkCancellation()
        guard let model else { return "" }
        let id = UUID()
        let previous = decoding?.task
        let task = Task {
            _ = await previous?.result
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
