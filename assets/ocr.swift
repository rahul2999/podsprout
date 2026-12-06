import Foundation
import Vision
import AppKit

for name in CommandLine.arguments.dropFirst() {
    let url = URL(fileURLWithPath: name)
    do {
        let request = VNRecognizeTextRequest()
        request.recognitionLevel = .accurate
        request.usesLanguageCorrection = false
        let handler = VNImageRequestHandler(url: url, options: [:])
        try handler.perform([request])
        print("\n# \(url.lastPathComponent)")
        for result in request.results ?? [] {
            if let text = result.topCandidates(1).first { print(text.string) }
        }
    } catch {
        fputs("Cannot read \(name): \(error)\n", stderr)
        exit(1)
    }
}
