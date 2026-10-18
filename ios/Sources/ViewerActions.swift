import SwiftUI
import Photos
import UniformTypeIdentifiers

// MARK: - Shared viewer actions (design spec section 4.5)

/// A share item that fetches the original bytes only when a share target asks for them,
/// so opening the share sheet costs nothing until the user picks somewhere to send it.
struct SharedResultImage: Transferable {
    let server: String
    let asset: Asset

    static var transferRepresentation: some TransferRepresentation {
        DataRepresentation(exportedContentType: .image) { item in
            try await ComfyClient(server: item.server).fetchAsset(item.asset)
        }
    }
}

/// Shown in a share preview before the thumbnail has loaded.
let sharePlaceholderImage = UIImage(systemName: "photo") ?? UIImage()

/// Writing to Photos, with the add-only request the spec calls for.
enum PhotoLibrarySave {
    enum Outcome { case saved, denied, failed }

    static func write(_ data: Data) async -> Outcome {
        let status = await PHPhotoLibrary.requestAuthorization(for: .addOnly)
        guard status == .authorized || status == .limited else { return .denied }
        do {
            try await PHPhotoLibrary.shared().performChanges {
                PHAssetCreationRequest.forAsset().addResource(with: .photo, data: data, options: nil)
            }
            return .saved
        } catch {
            return .failed
        }
    }
}

/// The Save to Photos flow shared by the viewer and the history rows: a symbol swap for
/// 1.6s on success, an alert when access is off, and nothing else on screen.
@MainActor
@Observable
final class PhotoSave {
    enum State: Equatable { case idle, saving, saved, failed }

    private(set) var state: State = .idle
    var showsDenied = false

    var symbol: String { state == .saved ? "checkmark" : "square.and.arrow.down" }

    /// Returns false when the write failed, so the caller can report it.
    @discardableResult
    func save(_ data: Data) async -> Bool {
        guard state != .saving else { return true }
        state = .saving
        switch await PhotoLibrarySave.write(data) {
        case .saved:
            state = .saved
            Task {
                try? await Task.sleep(for: .seconds(1.6))
                if state == .saved { state = .idle }
            }
            return true
        case .denied:
            state = .idle
            showsDenied = true
            return true
        case .failed:
            state = .idle
            return false
        }
    }
}

private struct PhotoSaveModifier: ViewModifier {
    @Bindable var save: PhotoSave
    @Environment(\.openURL) private var openURL

    func body(content: Content) -> some View {
        content
            .alert("Photos access is off", isPresented: $save.showsDenied) {
                Button("Open Settings") {
                    if let url = URL(string: UIApplication.openSettingsURLString) { openURL(url) }
                }
                Button("Cancel", role: .cancel) {}
            } message: {
                Text("Allow Comfy Studio to add images in Settings.")
            }
            .sensoryFeedback(.success, trigger: save.state, condition: { _, state in state == .saved })
    }
}

extension View {
    /// Save to Photos feedback, shared by the viewer and the history rows.
    func photoSave(_ save: PhotoSave) -> some View {
        modifier(PhotoSaveModifier(save: save))
    }

    /// The delete prompt, shared by the viewer and the history rows (design spec section 4.5).
    func confirmDelete(isPresented: Binding<Bool>, onDelete: @escaping () async -> Void) -> some View {
        confirmationDialog("Delete from the server?", isPresented: isPresented, titleVisibility: .visible) {
            Button("Delete image", role: .destructive) {
                Task { await onDelete() }
            }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("This removes the image from ComfyUI. This can't be undone.")
        }
    }
}
