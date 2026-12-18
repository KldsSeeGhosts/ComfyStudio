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
/// and Generate pinned at the bottom in a safe-area inset above the keyboard. The pane
/// scrolls on its own; the picture pane beside it never moves with it or the keyboard.
///
/// The pane ignores the system keyboard inset and lifts the action bar by the keyboard
/// frame's measured overlap instead. With a hardware keyboard only the prompt's suggestion
/// strip shows, and the system inset left the bar partly under it.
struct EditPane: View {
    @Bindable var model: StudioModel

    /// The docked keyboard's frame in window coordinates, `.null` while hidden.
    @State private var keyboardFrame: CGRect = .null
    @State private var windowHeight: CGFloat = 0
    /// The pane's bottom edge in window coordinates, without any keyboard inset.
    @State private var paneBottom: CGFloat = 0

    /// How far a docked keyboard reaches above the pane's bottom edge. Zero when hidden,
    /// floating or undocked (a frame that does not reach the window's bottom).
    static func keyboardOverlap(keyboard: CGRect, windowHeight: CGFloat, paneBottom: CGFloat) -> CGFloat {
        guard !keyboard.isNull, keyboard.height > 0, windowHeight > 0,
              keyboard.maxY >= windowHeight - 1 else { return 0 }
        return max(0, paneBottom - keyboard.minY)
    }

    private var keyboardOverlap: CGFloat {
        Self.keyboardOverlap(keyboard: keyboardFrame, windowHeight: windowHeight, paneBottom: paneBottom)
    }

    var body: some View {
        VStack(spacing: 0) {
            ScrollView {
                EditSections(model: model)
                    .padding(.top, 14)
                    .padding(.bottom, 16)
            }
            .scrollIndicators(.hidden)
            .scrollDismissesKeyboard(.interactively)
            // No system edge line under the header; the fade below does that job.
            .scrollEdgeEffectHidden(true, for: .vertical)
            // Rows soften into the tabs and the action bar instead of cutting off.
            .mask {
                VStack(spacing: 0) {
                    LinearGradient(colors: [.black.opacity(0), .black], startPoint: .top, endPoint: .bottom)
                        .frame(height: 22)
                    Rectangle()
                    LinearGradient(colors: [.black, .black.opacity(0)], startPoint: .top, endPoint: .bottom)
                        .frame(height: 10)
                }
            }
        }
        .background(Palette.ground)
        .safeAreaInset(edge: .bottom, spacing: 0) {
            EditActionBar(model: model)
                .padding(.bottom, keyboardOverlap)
                .background(Palette.ground)
        }
        .onGeometryChange(for: CGFloat.self) { $0.frame(in: .global).maxY } action: { paneBottom = $0 }
        .ignoresSafeArea(.keyboard, edges: .bottom)
        .onReceive(NotificationCenter.default.publisher(for: UIResponder.keyboardWillChangeFrameNotification)) { note in
            updateKeyboard(note)
        }
        .onReceive(NotificationCenter.default.publisher(for: UIResponder.keyboardWillHideNotification)) { _ in
            withAnimation(Motion.snappy) { keyboardFrame = .null }
        }
    }

    private func updateKeyboard(_ note: Notification) {
        guard let raw = note.userInfo?[UIResponder.keyboardFrameEndUserInfoKey] as? NSValue,
              let window = UIApplication.shared.connectedScenes
                  .compactMap({ ($0 as? UIWindowScene)?.keyWindow }).first
        else { return }
        // The end frame is in screen coordinates; the pane measures in its window's.
        let frame = window.convert(raw.cgRectValue, from: window.screen.coordinateSpace)
        windowHeight = window.bounds.height
        withAnimation(Motion.snappy) { keyboardFrame = frame }
    }
}

// MARK: - Edit sections (sheet and wide pane)

/// Run row, Prompt, then the look of the next run (model, ratio and size, LoRAs, seed)
/// and Advanced. Prompt binds the same control as the composer, so the draft, caret and
/// suggestions carry across layouts. A graph with no editable prompt says so plainly.
struct EditSections: View {
    @Bindable var model: StudioModel
    /// True when the monitoring strip already shows progress and Stop: the run row
    /// then carries only the next-run line, never a second progress card.
    var compactRunRow = false
    @Environment(\.colorSchemeContrast) private var contrast

    var body: some View {
        VStack(alignment: .leading, spacing: 20) {
            RunRow(model: model, compact: compactRunRow)
            if let control = ComposerPrompt.main(model.controls) {
                VStack(alignment: .leading, spacing: 8) {
                    HStack(spacing: 8) {
                        SectionLabel(text: "Prompt")
                        Spacer(minLength: 8)
                        if model.workflowPromptDiffersFromDefault {
                            Button("Use workflow's prompt") { model.restoreWorkflowDefaultPrompt() }
                                .font(.studio(.footnote, strong: true))
                                .foregroundStyle(Palette.accentText)
                                .frame(minHeight: 44)
                                .accessibilityHint("Replaces the draft prompt and avoid with this workflow's own text")
                        }
                    }
                    .padding(.leading, 4)
                    PromptEditor(
                        text: Binding(
                            get: { model.control(id: control.id)?.value.stringValue ?? "" },
                            set: { model.setValue(control: model.control(id: control.id) ?? control, value: .string($0)) }
                        ),
                        negative: false,
                        minHeight: 44,
                        maxHeight: 160,
                        placeholder: "Describe an image",
                        fieldKey: "prompt"
                    )
                    .id("edit-prompt")
                    .padding(14)
                    .background(Palette.raised, in: .rect(cornerRadius: 12, style: .continuous))
                    .overlay {
                        RoundedRectangle(cornerRadius: 12, style: .continuous)
                            .strokeBorder(contrast == .increased ? Palette.separatorStrong : Palette.separator,
                                          lineWidth: contrast == .increased ? 1 : 0.5)
                    }
                }
                .padding(.horizontal, 16)
            } else if model.workflow != nil || model.pendingWorkflowName == nil {
                NoPromptNotice(hasWorkflow: model.workflow != nil)
                    .padding(14)
                    .background(Palette.raised, in: .rect(cornerRadius: 12, style: .continuous))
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
    var compact = false

    private var showsCompactLine: Bool {
        model.autoWaitingForTyping || model.auto || !model.nextRunChanges.isEmpty
    }

    var body: some View {
        if (model.isRunning || model.autoWaitingForTyping) && (!compact || showsCompactLine) {
            VStack(alignment: .leading, spacing: 6) {
                // Header and progress bar belong to the live run only. While Auto
                // waits for typing no run is live, and the finished run's step
                // count would sit there stale above the waiting line.
                if !compact && model.isRunning {
                HStack(spacing: 6) {
                    LiveDot(color: Palette.accentSoft)
                    Text(model.isRunning ? "Running" : "Next run")
                        .font(.studio(.subheadline, strong: true))
                        .foregroundStyle(Palette.text1)
                    if model.progressMax > 0 {
                        Text("\(Int(model.progressValue)) / \(Int(model.progressMax))")
                            .font(.studio(.subheadline).monospacedDigit())
                            .foregroundStyle(Palette.text3)
                    } else if model.runState == .queued {
                        Text("Queued").font(.studio(.subheadline)).foregroundStyle(Palette.text3)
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
                }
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
                .font(.studio(.footnote)).foregroundStyle(Palette.text3)
        } else if model.auto {
            HStack(spacing: 6) {
                Image(systemName: "infinity")
                    .font(.studio(.caption, strong: true))
                    .foregroundStyle(Palette.accentText)
                if changes.isEmpty {
                    Text("Auto runs next, same draft").font(.studio(.footnote)).foregroundStyle(Palette.text2)
                } else {
                    Text("Auto runs next with").font(.studio(.footnote)).foregroundStyle(Palette.text2)
                    badges(changes)
                }
            }
        } else if !changes.isEmpty {
            HStack(spacing: 6) {
                Text("Next run").font(.studio(.footnote)).foregroundStyle(Palette.text3)
                badges(changes)
            }
        }
    }

    private func badges(_ changes: [String]) -> some View {
        HStack(spacing: 4) {
            ForEach(Array(changes.prefix(4)), id: \.self) { field in
                Text(field)
                    .font(.studio(.caption, strong: true))
                    .foregroundStyle(Palette.text2)
                    .padding(.horizontal, 7)
                    .frame(height: 20)
                    .background(Palette.fill2, in: .capsule)
            }
            if changes.count > 4 {
                Text("+\(changes.count - 4)")
                    .font(.studio(.caption, strong: true))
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
                        .font(.studio(.subheadline, strong: true))
                        .foregroundStyle(Palette.text1)
                    Text(stepText)
                        .font(.studio(.subheadline).monospacedDigit())
                        .foregroundStyle(Palette.text3)
                }
                if model.isRunning {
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

// MARK: - Compact Edit panel (in layout, under the picture)

/// The Edit sheet as an in-layout panel: the picture above refits to the space this panel
/// does not take, instead of hiding under a sheet. The grabber drags between the 0.55
/// detent, large (monitoring strip pinned, picture gone), and closed. With the keyboard
/// up the strip pins under the grabber and the form scrolls clear of the tag accessory
/// and the action bar, which sit flush above the keyboard in that order.
struct EditPanelContent: View {
    @Bindable var model: StudioModel
    @Binding var fraction: CGFloat
    @Binding var keyboardVisible: Bool
    var containerHeight: CGFloat
    var onClose: () -> Void

    @State private var dragStart: CGFloat?

    private var showsStrip: Bool {
        (fraction >= 0.85 || keyboardVisible)
            && (model.isRunning || model.latestImage != nil
                || model.results.contains { $0.media == "image" })
    }

    var body: some View {
        VStack(spacing: 0) {
            grabber
            if showsStrip {
                MonitoringStrip(model: model) {
                    withAnimation(Motion.snappy) { fraction = 0.55 }
                    dismissKeyboard()
                }
                .transition(.opacity)
            }
            ScrollView {
                EditSections(model: model, compactRunRow: showsStrip)
                    .padding(.top, 8)
                    // Clear of the tag strip (44) and the caret line while the keyboard is up.
                    .padding(.bottom, keyboardVisible ? 76 : 24)
            }
            .scrollIndicators(.hidden)
            .scrollDismissesKeyboard(.interactively)
            .background(Palette.ground)
        }
        .background(Palette.ground)
        .safeAreaInset(edge: .bottom, spacing: 0) {
            EditActionBar(model: model, dismissesKeyboardOnGenerate: true)
        }
        .animation(Motion.snappy, value: showsStrip)
    }

    private var grabber: some View {
        HStack(spacing: 8) {
            Spacer(minLength: 44)
            Capsule()
                .fill(Palette.text3)
                .frame(width: 38, height: 5)
            Spacer(minLength: 8)
            Button("Done", action: onClose)
                .font(.studio(.subheadline, strong: true))
                .foregroundStyle(Palette.text1)
                .frame(minWidth: 44, minHeight: 44)
                .contentShape(.rect)
        }
        .padding(.horizontal, 12)
        .frame(height: 44)
        .contentShape(.rect)
        .gesture(
            DragGesture(minimumDistance: 6)
                .onChanged { value in
                    let start = dragStart ?? { dragStart = fraction; return fraction }()
                    let delta = containerHeight > 0 ? -value.translation.height / containerHeight : 0
                    fraction = min(max(start + delta, 0.30), 0.95)
                }
                .onEnded { _ in
                    dragStart = nil
                    withAnimation(Motion.snappy) {
                        if fraction < 0.40 {
                            onClose()
                        } else if fraction < 0.72 {
                            fraction = 0.55
                        } else {
                            fraction = 0.92
                        }
                    }
                }
        )
        .accessibilityLabel("Edit panel")
        .accessibilityHint("Drag down to close, up for the large editor")
        .accessibilityActions {
            Button("Compact") { withAnimation(Motion.snappy) { fraction = 0.55 } }
            Button("Large") { withAnimation(Motion.snappy) { fraction = 0.92 } }
            Button("Close") { onClose() }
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
