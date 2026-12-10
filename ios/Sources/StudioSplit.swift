import SwiftUI

// MARK: - Studio layout by available space (design spec 4.3.3)

/// Studio picks its layout from the space its window gives it, never from the device,
/// orientation, idiom or size class. iPhone Duo resizes the app between its outer and inner
/// display, so the same check covers the folded phone, the unfolded phone, iPad multitasking
/// and iPhone landscape.
enum StudioLayout: Equatable {
    /// One column: the stage with the composer floating at the bottom, Edit in a sheet.
    case stacked
    /// The picture pane leading and the Edit pane trailing at the given width (brief 9.3).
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

// MARK: - Edit pane (trailing, wide only)

/// The picture pane leads and this pane trails (brief 9.3), so both platforms read
/// "picture, then controls". Run row, Prompt, then the shared sections, with Auto, Stop
/// and Generate pinned at the bottom in a safe-area inset above the keyboard.
struct EditPane: View {
    @Bindable var model: StudioModel

    var body: some View {
        ScrollView {
            EditSections(model: model)
                .padding(.top, 8)
                .padding(.bottom, 16)
        }
        .scrollIndicators(.hidden)
        .scrollDismissesKeyboard(.interactively)
        .background(Palette.ground)
        .safeAreaInset(edge: .bottom, spacing: 0) {
            EditActionBar(model: model)
        }
    }
}

// MARK: - Edit sections (sheet and wide pane)

/// The desktop panel's order: run row, Prompt, Avoid, Workflow, Model, Size, settings,
/// LoRAs, all controls. Prompt binds the same control as the floating composer, so the
/// draft, caret and suggestions carry across layouts.
struct EditSections: View {
    @Bindable var model: StudioModel
    @Environment(\.colorSchemeContrast) private var contrast

    var body: some View {
        VStack(alignment: .leading, spacing: 20) {
            RunRow(model: model)
            if let control = ComposerPrompt.main(model.controls) {
                VStack(alignment: .leading, spacing: 8) {
                    SectionLabel(text: "Prompt")
                        .padding(.leading, 4)
                    PromptEditor(
                        text: Binding(
                            get: { model.control(id: control.id)?.value.stringValue ?? "" },
                            set: { model.setValue(control: model.control(id: control.id) ?? control, value: .string($0)) }
                        ),
                        negative: false,
                        minHeight: 44,
                        maxHeight: 160,
                        placeholder: "Describe an image"
                    )
                    .padding(14)
                    .background(Palette.raised, in: .rect(cornerRadius: 12, style: .continuous))
                    .overlay {
                        RoundedRectangle(cornerRadius: 12, style: .continuous)
                            .strokeBorder(contrast == .increased ? Palette.separatorStrong : Palette.separator,
                                          lineWidth: contrast == .increased ? 1 : 0.5)
                    }
                }
                .padding(.horizontal, 16)
            }
            TuneSections(model: model)
        }
    }
}

// MARK: - Run row

/// What is running and what the next run will use, at the top of the Edit sections.
/// The running job is the submit-time snapshot; edits here are the next draft only.
/// One VoiceOver element with a Stop custom action. Hidden while nothing runs.
struct RunRow: View {
    @Bindable var model: StudioModel

    var body: some View {
        if model.isRunning || model.autoWaitingForTyping {
            VStack(alignment: .leading, spacing: 6) {
                HStack(spacing: 6) {
                    LiveDot(color: Palette.accentSoft)
                    Text(model.isRunning ? "Running" : "Next run")
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(Palette.text1)
                    if model.progressMax > 0 {
                        Text("\(Int(model.progressValue)) / \(Int(model.progressMax))")
                            .font(.subheadline.monospacedDigit())
                            .foregroundStyle(Palette.text3)
                    } else if model.runState == .queued {
                        Text("Queued").font(.subheadline).foregroundStyle(Palette.text3)
                    }
                    Spacer(minLength: 8)
                    if model.isRunning {
                        Button {
                            Task { await model.stop() }
                        } label: {
                            RoundedRectangle(cornerRadius: 3, style: .continuous)
                                .fill(Palette.fault)
                                .frame(width: 11, height: 11)
                                .frame(width: 44, height: 44)
                                .background(Palette.fault.opacity(0.12), in: .circle)
                                .contentShape(.circle)
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel("Stop run")
                    }
                }
                GeometryReader { proxy in
                    ZStack(alignment: .leading) {
                        Capsule().fill(Palette.fill3)
                        Capsule().fill(Palette.accentSoft)
                            .frame(width: proxy.size.width * min(max(model.progress, 0), 1))
                            .animation(Motion.linear, value: model.progress)
                    }
                }
                .frame(height: 3)
                nextRunLine
            }
            .padding(12)
            .background(Palette.accentWash, in: .rect(cornerRadius: 12, style: .continuous))
            .padding(.horizontal, 16)
            .accessibilityElement(children: .combine)
            .accessibilityLabel(accessibilityText)
            .accessibilityActions {
                if model.isRunning {
                    Button("Stop") { Task { await model.stop() } }
                }
            }
        }
    }

    @ViewBuilder
    private var nextRunLine: some View {
        let changes = model.nextRunChanges
        if model.autoWaitingForTyping {
            Text("Waiting for you to finish typing")
                .font(.footnote).foregroundStyle(Palette.text3)
        } else if model.auto {
            HStack(spacing: 6) {
                Image(systemName: "infinity")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(Palette.accentText)
                if changes.isEmpty {
                    Text("Auto runs next, same draft").font(.footnote).foregroundStyle(Palette.text2)
                } else {
                    Text("Auto runs next with").font(.footnote).foregroundStyle(Palette.text2)
                    badges(changes)
                }
            }
        } else if !changes.isEmpty {
            HStack(spacing: 6) {
                Text("Next run").font(.footnote).foregroundStyle(Palette.text3)
                badges(changes)
            }
        }
    }

    private func badges(_ changes: [String]) -> some View {
        HStack(spacing: 4) {
            ForEach(Array(changes.prefix(4)), id: \.self) { field in
                Text(field)
                    .font(.caption.weight(.medium))
                    .foregroundStyle(Palette.text2)
                    .padding(.horizontal, 7)
                    .frame(height: 20)
                    .background(Palette.fill2, in: .capsule)
            }
            if changes.count > 4 {
                Text("+\(changes.count - 4)")
                    .font(.caption.weight(.medium))
                    .foregroundStyle(Palette.text3)
            }
        }
    }

    private var accessibilityText: String {
        var parts: [String] = []
        if model.isRunning {
            parts.append(model.progressMax > 0
                ? "Running, step \(Int(model.progressValue)) of \(Int(model.progressMax))"
                : "Running")
        }
        let changes = model.nextRunChanges
        if model.autoWaitingForTyping {
            parts.append("Waiting for you to finish typing")
        } else if !changes.isEmpty {
            let list = changes.map { $0.lowercased() }.joined(separator: ", ")
            parts.append(model.auto ? "Auto runs next with \(list)" : "Next run changes \(list)")
        } else if model.auto {
            parts.append("Auto runs next with the same draft")
        }
        return parts.joined(separator: ". ")
    }
}

// MARK: - Monitoring strip (compact Edit sheet at large detent or keyboard up)

/// A 64 pt strip under the sheet's grabber: the live frame or shown take as a 48 pt
/// thumbnail, the step count and Stop. Tapping the thumbnail drops the sheet to 0.55,
/// where the picture is visible above it again.
struct MonitoringStrip: View {
    @Bindable var model: StudioModel
    var onThumbnailTap: () -> Void

    @State private var thumbnail: UIImage?

    var body: some View {
        HStack(spacing: 10) {
            Button(action: onThumbnailTap) {
                Group {
                    if let image = model.latestImage ?? thumbnail {
                        Image(uiImage: image).resizable().aspectRatio(contentMode: .fill)
                    } else {
                        Palette.well
                    }
                }
                .frame(width: 48, height: 48)
                .clipShape(.rect(cornerRadius: 8, style: .continuous))
                .contentShape(.rect(cornerRadius: 8, style: .continuous))
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Show picture")
            .accessibilityHint("Shrinks the sheet so the picture is visible above it")

            VStack(alignment: .leading, spacing: 4) {
                HStack(spacing: 6) {
                    if model.isRunning { LiveDot(color: Palette.accentSoft) }
                    Text(model.isRunning ? "Running" : "Picture")
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(Palette.text1)
                    Text(stepText)
                        .font(.subheadline.monospacedDigit())
                        .foregroundStyle(Palette.text3)
                }
                GeometryReader { proxy in
                    ZStack(alignment: .leading) {
                        Capsule().fill(Palette.fill3)
                        Capsule().fill(Palette.accentSoft)
                            .frame(width: proxy.size.width * min(max(model.progress, 0), 1))
                            .animation(Motion.linear, value: model.progress)
                    }
                }
                .frame(height: 3)
            }
            Spacer(minLength: 8)
            if model.isRunning {
                Button {
                    Task { await model.stop() }
                } label: {
                    RoundedRectangle(cornerRadius: 3, style: .continuous)
                        .fill(Palette.fault)
                        .frame(width: 11, height: 11)
                        .frame(width: 44, height: 44)
                        .background(Palette.fault.opacity(0.12), in: .circle)
                        .contentShape(.circle)
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Stop run")
            }
        }
        .padding(.horizontal, 12)
        .frame(height: 64)
        .background(Palette.raised)
        .task(id: newestId) { await loadThumbnail() }
    }

    private var newestId: String? { model.results.first { $0.media == "image" }?.id }

    private var stepText: String {
        guard model.isRunning else { return "" }
        if model.progressMax > 0 { return "\(Int(model.progressValue)) / \(Int(model.progressMax))" }
        return model.runState == .queued ? "Queued" : ""
    }

    private func loadThumbnail() async {
        guard model.latestImage == nil, let newestId,
              let result = model.results.first(where: { $0.id == newestId }) else { return }
        thumbnail = await model.thumbnail(for: result, maxPixel: 120)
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
