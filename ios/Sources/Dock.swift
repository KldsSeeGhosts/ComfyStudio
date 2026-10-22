import SwiftUI

// MARK: - Dock (design spec 6.1)

struct Dock: View {
    @Bindable var model: StudioModel
    @State private var generatePressed = false

    private static let runCounts = [1, 2, 3, 4, 6, 8, 12, 16]

    var body: some View {
        HStack(spacing: 10) {
            generateControl
            autoButton
        }
        .dynamicTypeSize(...DynamicTypeSize.accessibility1)
    }

    private var isDisabled: Bool { model.connection != .connected }

    private var generateControl: some View {
        HStack(spacing: 0) {
            generateZone
            Rectangle()
                .fill(isDisabled ? Palette.separatorStrong : Palette.onStrong.opacity(0.2))
                .frame(width: 1)
                .padding(.vertical, 14)
            countZone
        }
        .frame(height: 52)
        .background(fill, in: .capsule)
        .foregroundStyle(label)
        .clipShape(.capsule)
        .scaleEffect(generatePressed && !isDisabled ? 0.98 : 1)
        .animation(.easeOut(duration: Motion.fast), value: generatePressed)
        .disabled(isDisabled)
    }

    @ViewBuilder
    private var generateZone: some View {
        if model.isRunning {
            generateButton
                .contextMenu {
                    Button {
                        Task { await model.stop() }
                    } label: {
                        Label("Stop this run", systemImage: "stop.circle")
                    }
                    Button(role: .destructive) {
                        Task { await model.stopAll() }
                    } label: {
                        Label("Stop and clear queue", systemImage: "xmark.circle")
                    }
                }
        } else {
            generateButton
        }
    }

    private var generateButton: some View {
        Button {
            Task {
                if model.isRunning { await model.stop() }
                else { await model.generate() }
            }
        } label: {
            HStack(spacing: 8) {
                Image(systemName: model.isRunning ? "stop.fill" : "sparkle")
                Text(model.isRunning ? "Stop" : "Generate")
                    .font(.headline)
                    .lineLimit(1)
            }
            .frame(maxWidth: .infinity, minHeight: 52)
            .contentShape(.rect)
            .overlay(alignment: .bottom) {
                if model.isRunning && !isDisabled {
                    GeometryReader { proxy in
                        Capsule()
                            .fill(Palette.onStrong.opacity(0.15))
                            .overlay(alignment: .leading) {
                                Capsule()
                                    .fill(Palette.accent)
                                    .frame(width: proxy.size.width * min(max(model.progress, 0), 1))
                                    .animation(Motion.linear, value: model.progress)
                            }
                    }
                    .frame(height: 3)
                    .padding(.horizontal, 24)
                    .padding(.bottom, 7)
                    .allowsHitTesting(false)
                }
            }
        }
        .buttonStyle(GenerateButtonStyle(pressed: $generatePressed))
        .sensoryFeedback(.impact(flexibility: .soft), trigger: model.runState == .idle)
    }

    /// At least 72pt run count zone; its count applies to the next batch.
    private var countZone: some View {
        Menu {
            Picker("", selection: $model.runCount) {
                ForEach(Self.runCounts, id: \.self) { count in
                    Text("×\(count)").tag(count)
                }
            }
        } label: {
            HStack(spacing: 4) {
                Text("×\(model.runCount)")
                    .font(.body.monospacedDigit())
                    .lineLimit(1)
                    .fixedSize()
                Image(systemName: "chevron.up.chevron.down")
                    .font(.caption2)
                    .opacity(0.75)
            }
            .fixedSize()
            .frame(minWidth: 72)
            .frame(height: 52)
            .contentShape(.rect)
        }
        .sensoryFeedback(.selection, trigger: model.runCount)
        .accessibilityLabel("Images per run")
        .accessibilityValue("\(model.runCount)")
    }

    private var fill: Color {
        if isDisabled { return Palette.fill2 }
        return generatePressed ? Palette.strongPressed : Palette.strong
    }

    private var label: Color {
        if isDisabled { return Palette.text3 }
        return Palette.onStrong
    }

    private struct GenerateButtonStyle: ButtonStyle {
        @Binding var pressed: Bool

        func makeBody(configuration: Configuration) -> some View {
            configuration.label
                .onChange(of: configuration.isPressed) { _, isPressed in
                    pressed = isPressed
                }
                .onDisappear { pressed = false }
        }
    }

    private var autoButton: some View {
        Button {
            model.auto.toggle()
        } label: {
            Image(systemName: "arrow.triangle.2.circlepath")
                .font(.system(size: 20))
                .foregroundStyle(model.auto ? Palette.text1 : Palette.text3)
                .frame(width: 52, height: 52)
                .glassEffect(.regular.tint(model.auto ? Palette.text1.opacity(0.12) : .clear).interactive(), in: .circle)
        }
        .accessibilityLabel("Auto")
        .accessibilityValue(model.auto ? "On" : "Off")
        .accessibilityHint("Queues another run when the queue is empty.")
    }
}
