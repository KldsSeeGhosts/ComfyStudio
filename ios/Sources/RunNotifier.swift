import UIKit
import UserNotifications

// MARK: - Run finished notifications

/// Posts a local notification when a run this device queued finishes while the app is not
/// in the foreground, for example after folding iPhone Duo or switching apps.
///
/// There is no push from ComfyUI, so this only works while the app can still run: iOS gives
/// a backgrounded app a short window (`beginBackgroundTask`), and the WebSocket sees the run
/// finish inside it. A run that finishes after iOS suspends the app shows up in Studio and
/// History when you come back, without a notification.
@MainActor
final class RunNotifier {
    private static let requestId = "comfy-studio.run-finished"
    private var backgroundTask: UIBackgroundTaskIdentifier = .invalid
    /// Runs, images and other files finished since the app last came to the foreground.
    private var away = RunTally()

    /// Asks for permission the first time; later calls only read the current answer.
    @discardableResult
    func requestAuthorization() async -> Bool {
        switch await authorizationStatus() {
        case .authorized, .provisional, .ephemeral:
            return true
        case .notDetermined:
            return (try? await UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .sound])) ?? false
        default:
            return false
        }
    }

    private func authorizationStatus() async -> UNAuthorizationStatus {
        await withCheckedContinuation { continuation in
            UNUserNotificationCenter.current().getNotificationSettings { settings in
                continuation.resume(returning: settings.authorizationStatus)
            }
        }
    }

    // MARK: Background time

    func beginBackgroundTime() {
        guard backgroundTask == .invalid else { return }
        backgroundTask = UIApplication.shared.beginBackgroundTask(withName: "Comfy Studio run") { [weak self] in
            MainActor.assumeIsolated { self?.endBackgroundTime() }
        }
    }

    func endBackgroundTime() {
        guard backgroundTask != .invalid else { return }
        UIApplication.shared.endBackgroundTask(backgroundTask)
        backgroundTask = .invalid
    }

    // MARK: Posting

    /// One notification that updates in place as runs finish: "Your image is ready", then
    /// "3 images are ready". A run with no image says the run finished instead.
    func runFinished(workflow: String, prompt: String?, images: Int, otherOutputs: Int, image: UIImage?, remaining: Int) async {
        guard UIApplication.shared.applicationState != .active else { return }
        let status = await authorizationStatus()
        guard status == .authorized || status == .provisional || status == .ephemeral else { return }
        away.add(images: images, otherOutputs: otherOutputs)

        let content = UNMutableNotificationContent()
        content.title = away.title
        content.subtitle = workflow
        let promptLine = prompt.map { String($0.prefix(140)) } ?? ""
        let queueLine = remaining > 0 ? "\(remaining) more in the queue." : ""
        content.body = [promptLine, queueLine].filter { !$0.isEmpty }.joined(separator: "\n")
        content.sound = .default
        content.threadIdentifier = "runs"
        if let attachment = Self.attachment(for: image) {
            content.attachments = [attachment]
        }
        let request = UNNotificationRequest(identifier: Self.requestId, content: content, trigger: nil)
        UNUserNotificationCenter.current().add(request) { error in
            if let error { NSLog("RunNotifier: %@", error.localizedDescription) }
        }
    }

    /// Back in the app: the result is on screen, so the waiting notification goes.
    func clearDelivered() {
        away = RunTally()
        UNUserNotificationCenter.current().removeDeliveredNotifications(withIdentifiers: [Self.requestId])
    }

    /// Notification attachments must be files; iOS moves the file into its own store.
    private static func attachment(for image: UIImage?) -> UNNotificationAttachment? {
        guard let data = image?.jpegData(compressionQuality: 0.85) else { return nil }
        let url = FileManager.default.temporaryDirectory
            .appendingPathComponent("run-\(UUID().uuidString.lowercased())")
            .appendingPathExtension("jpg")
        do {
            try data.write(to: url, options: .atomic)
            return try UNNotificationAttachment(identifier: "image", url: url, options: nil)
        } catch {
            try? FileManager.default.removeItem(at: url)
            return nil
        }
    }
}

/// What finished while the app was away, and the notification title that says it accurately.
struct RunTally: Equatable {
    var runs = 0
    var images = 0
    var otherOutputs = 0

    mutating func add(images: Int, otherOutputs: Int) {
        runs += 1
        self.images += max(0, images)
        self.otherOutputs += max(0, otherOutputs)
    }

    var title: String {
        if images == 1 { return "Your image is ready" }
        if images > 1 { return "\(images) images are ready" }
        if otherOutputs > 0 { return runs == 1 ? "Your run is ready" : "\(runs) runs are ready" }
        return runs == 1 ? "Your run finished" : "\(runs) runs finished"
    }
}
