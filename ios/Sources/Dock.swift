import SwiftUI

// MARK: - Dock (design spec 6.1)

struct Dock: View {
    @Bindable var model: StudioModel

    private static let runCounts = [1, 2, 3, 4, 6, 8, 12, 16]

    var body: some View {
        HStack(spacing: 10) {
            generateControl
            autoButton
        }
    }

    private var isDisabled: Bool { model.connection != .connected }

    private var generateControl: some View {
        HStack(spacing: 0) {
            generateZone
            Rectangle()
                .fill(isDisabled ? Palette.ruleStrong : Color.white.opacity(0.2))
                .frame(width: 1)
                .padding(.vertical, 14)
            countZone
        }
        .frame(height: 52)
        .background(fill, in: .capsule)
        .foregroundStyle(label)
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
            }
            .frame(maxWidth: .infinity, minHeight: 52)
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .sensoryFeedback(.impact(flexibility: .soft), trigger: model.runState == .idle)
    }

    /// 72pt run count zone; its count applies to the next batch.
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
                Image(systemName: "chevron.up.chevron.down")
                    .font(.caption2)
                    .opacity(0.75)
            }
            .frame(width: 72, height: 52)
            .contentShape(.rect)
        }
        .sensoryFeedback(.selection, trigger: model.runCount)
        .accessibilityLabel("Images per run")
        .accessibilityValue("\(model.runCount)")
    }

    private var fill: Color {
        if isDisabled { return Palette.linen }
        return model.isRunning ? Palette.ink : Palette.clay
    }

    private var label: Color {
        if isDisabled { return Palette.ink3 }
        return model.isRunning ? Palette.parchment : .white
    }

    private var autoButton: some View {
        Button {
            model.auto.toggle()
        } label: {
            Image(systemName: "arrow.triangle.2.circlepath")
                .font(.system(size: 20))
                .foregroundStyle(model.auto ? Palette.clayText : Palette.ink2)
                .frame(width: 52, height: 52)
                .background(model.auto ? Palette.clayWash : Palette.vellum, in: .circle)
        }
        .accessibilityLabel("Auto")
        .accessibilityValue(model.auto ? "On" : "Off")
        .accessibilityHint("Queues another run when the queue is empty.")
    }
}
