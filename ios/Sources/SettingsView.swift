import SwiftUI

// MARK: - Settings (design spec section 4.6)

struct SettingsView: View {
    @Bindable var model: StudioModel

    var body: some View {
        NavigationStack {
            Form {
                Section("Server") {
                    Button {
                        Task { await model.connect() }
                    } label: {
                        HStack {
                            VStack(alignment: .leading, spacing: 2) {
                                Text(model.serverName).font(.body).foregroundStyle(Palette.ink)
                                Text(model.serverURL)
                                    .font(.footnote.monospaced())
                                    .foregroundStyle(Palette.ink3)
                            }
                            Spacer()
                            switch model.connection {
                            case .connected: Image(systemName: "checkmark.circle.fill").foregroundStyle(Palette.ok)
                            case .connecting: ProgressView()
                            case .offline: Image(systemName: "wifi.slash").foregroundStyle(Palette.fault)
                            }
                        }
                    }
                    if let stats = model.stats {
                        HStack {
                            Text("ComfyUI").foregroundStyle(Palette.ink)
                            Spacer()
                            Text(stats.system?.comfyuiVersion ?? "")
                                .font(.numeric)
                                .foregroundStyle(Palette.ink2)
                        }
                        HStack {
                            Text("Server file helper").foregroundStyle(Palette.ink)
                            Spacer()
                            if model.helperInstalled {
                                Label("Installed", systemImage: "checkmark.seal.fill")
                                    .font(.footnote)
                                    .foregroundStyle(Palette.ok)
                            } else {
                                Label("Not installed", systemImage: "minus.circle")
                                    .font(.footnote)
                                    .foregroundStyle(Palette.ink3)
                            }
                        }
                    }
                }
                Section("Generation") {
                    Picker("Live preview", selection: Binding(
                        get: { model.settings.previewMethod },
                        set: { model.settings.previewMethod = $0 }
                    )) {
                        Text("Automatic").tag(PreviewMethod.auto)
                        Text("Fast color").tag(PreviewMethod.latent2rgb)
                        Text("Sharp (TAESD)").tag(PreviewMethod.taesd)
                        Text("Off").tag(PreviewMethod.none)
                    }
                    Picker("Image outputs", selection: Binding(
                        get: { model.settings.outputMode },
                        set: { model.settings.outputMode = $0 }
                    )) {
                        Text("Follow the workflow").tag(OutputMode.workflow)
                        Text("Always save").tag(OutputMode.save)
                        Text("Preview only").tag(OutputMode.preview)
                    }
                    Toggle("Live preview while running", isOn: Binding(
                        get: { model.settings.livePreview },
                        set: { model.settings.livePreview = $0 }
                    ))
                }
                Section("Prompt") {
                    Toggle("Tag suggestions", isOn: Binding(
                        get: { model.settings.tagSuggestions },
                        set: {
                            model.settings.tagSuggestions = $0
                            if $0 { Task { await model.loadTags() } }
                        }
                    ))
                    Picker("Insert tags with", selection: Binding(
                        get: { model.settings.tagStyle },
                        set: { model.settings.tagStyle = $0 }
                    )) {
                        Text("Spaces").tag(TagStyle.spaces)
                        Text("Underscores").tag(TagStyle.underscores)
                    }
                    .pickerStyle(.segmented)
                }
            }
            .navigationTitle("Settings")
            .navigationBarTitleDisplayMode(.large)
        }
    }
}
