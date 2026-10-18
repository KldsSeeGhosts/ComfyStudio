import SwiftUI

// MARK: - Dock (design spec 6.1)

struct Dock: View {
    @Bindable var model: StudioModel

    var body: some View {
        HStack(spacing: 10) {
            generateControl
            autoButton
        }
    }

    private var generateControl: some View {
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
                if !model.isRunning && model.runCount > 1 {
                    Text("×\(model.runCount)")
                        .font(.numeric)
                        .opacity(0.75)
                }
                Spacer(minLength: 0)
            }
            .padding(.horizontal, 20)
            .frame(height: 52)
            .frame(maxWidth: .infinity)
            .background(fill, in: .capsule)
            .foregroundStyle(model.isRunning ? Palette.parchment : .white)
        }
        .disabled(model.connection != .connected)
        .sensoryFeedback(.impact(flexibility: .soft), trigger: model.runState == .idle)
    }

    private var fill: Color {
        if model.connection != .connected { return Palette.linen }
        return model.isRunning ? Palette.ink : Palette.clay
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
