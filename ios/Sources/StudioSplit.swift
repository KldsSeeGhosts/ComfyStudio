import SwiftUI

// MARK: - Studio layout by available space (design spec 4.3.3)

/// Studio picks its layout from the space its window gives it, never from the device,
/// orientation, idiom or size class. iPhone Duo resizes the app between its outer and inner
/// display, so the same check covers the folded phone, the unfolded phone, iPad multitasking
/// and iPhone landscape.
enum StudioLayout: Equatable {
    /// One column: the stage with the composer floating at the bottom, Tune in a sheet.
    case stacked
    /// Tune and the composer in a leading pane of the given width, the stage beside it.
    case split(controlsWidth: CGFloat)

    /// Below this width the controls pane and the stage would both be too narrow to use.
    static let splitMinWidth: CGFloat = 600

    init(size: CGSize) {
        if size.width < Self.splitMinWidth {
            self = .stacked
        } else {
            self = .split(controlsWidth: size.width < 900 ? 340 : 380)
        }
    }
}

// MARK: - Tune pane (leading, wide only)

/// Avoid, Model and Sampling in one scroll view, with the composer pinned to the bottom of the
/// pane where both thumbs reach it. On a narrow screen the same sections live in the Tune sheet.
struct TunePane: View {
    @Bindable var model: StudioModel

    var body: some View {
        ScrollView {
            TuneSections(model: model)
                .padding(.top, 8)
                .padding(.bottom, 16)
        }
        .scrollIndicators(.hidden)
        .scrollDismissesKeyboard(.interactively)
        .safeAreaInset(edge: .bottom, spacing: 0) {
            Composer(model: model, onTune: nil, promptMinHeight: 44, promptMaxHeight: 200)
                .padding(.horizontal, 12)
                .padding(.bottom, 10)
                .padding(.top, 6)
                .background { ComposerFade() }
        }
    }
}

/// Canvas behind the composer, fading in above it, so content scrolls under it softly and
/// never shows between the composer and the bottom edge.
struct ComposerFade: View {
    var body: some View {
        VStack(spacing: 0) {
            LinearGradient(colors: [Palette.ground.opacity(0), Palette.ground], startPoint: .top, endPoint: .bottom)
                .frame(height: 24)
            Palette.ground
        }
        .padding(.top, -24)
        .ignoresSafeArea(edges: .bottom)
        .allowsHitTesting(false)
    }
}

/// The running run and everything waiting, each cancellable, in one card.
struct QueueCard: View {
    @Bindable var model: StudioModel

    var body: some View {
        VStack(spacing: 0) {
            ForEach(Array(model.queueEntries.enumerated()), id: \.element.id) { index, entry in
                if index > 0 {
                    Divider().overlay(Palette.separator)
                }
                QueueRow(model: model, promptId: entry.promptId, position: entry.position, running: entry.running)
                    .padding(.horizontal, 12)
                    .padding(.vertical, 8)
                    .background(entry.running ? Palette.accentWash : .clear)
            }
        }
        .background(Palette.raised, in: .rect(cornerRadius: 12, style: .continuous))
        .clipShape(.rect(cornerRadius: 12, style: .continuous))
        .overlay {
            RoundedRectangle(cornerRadius: 12, style: .continuous)
                .strokeBorder(Palette.separator, lineWidth: 0.5)
        }
    }
}

extension StudioModel {
    struct QueueEntry: Identifiable, Equatable {
        let promptId: String
        let position: Int
        let running: Bool
        var id: String { promptId }
    }

    /// Running first, then waiting runs in server order, numbered from 1 within each.
    var queueEntries: [QueueEntry] {
        let running = queue.queueRunning.enumerated().map {
            QueueEntry(promptId: $0.element.promptId, position: $0.offset + 1, running: true)
        }
        let waiting = queue.queuePending.enumerated().map {
            QueueEntry(promptId: $0.element.promptId, position: $0.offset + 1, running: false)
        }
        return running + waiting
    }
}
