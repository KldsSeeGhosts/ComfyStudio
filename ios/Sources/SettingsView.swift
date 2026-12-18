import SwiftUI

// MARK: - Settings (design spec section 4.6)

struct SettingsView: View {
    @Bindable var model: StudioModel
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize
    @State private var showsServers = false

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    // Opens Connect to change the address or check it again (spec 4.6).
                    Button {
                        showsServers = true
                    } label: {
                        HStack(spacing: 12) {
                            Image(systemName: "server.rack")
                                .foregroundStyle(Palette.text3)
                                .frame(width: 24)
                            VStack(alignment: .leading, spacing: 2) {
                                Text(model.serverName).font(.studio(.body)).foregroundStyle(Palette.text1)
                                Text(model.serverURL)
                                    .font(.footnote.monospaced())
                                    .foregroundStyle(Palette.text3)
                                    .lineLimit(1)
                                    .truncationMode(.middle)
                            }
                            Spacer()
                            switch model.connection {
                            case .connected: Image(systemName: "checkmark.circle.fill").foregroundStyle(Palette.ok)
                            case .connecting: ProgressView()
                            case .offline: Image(systemName: "wifi.slash").foregroundStyle(Palette.fault)
                            }
                            Image(systemName: "chevron.right")
                                .font(.studio(.footnote, strong: true))
                                .foregroundStyle(Palette.text4)
                        }
                        .contentShape(.rect)
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("Server, \(model.serverName)")
                    .accessibilityValue(model.connection.rawValue)
                    .accessibilityHint("Change the address or connect again")
                    if let stats = model.stats {
                        valueRow("ComfyUI") {
                            Text(stats.system?.comfyuiVersion ?? "")
                                .font(.numeric)
                                .foregroundStyle(Palette.text2)
                                .lineLimit(1)
                        }
                        valueRow("Server file helper") {
                            if model.helperInstalled {
                                Label("Installed", systemImage: "checkmark.seal.fill")
                                    .font(.studio(.footnote))
                                    .foregroundStyle(Palette.ok)
                            } else {
                                Label("Not installed", systemImage: "minus.circle")
                                    .font(.studio(.footnote))
                                    .foregroundStyle(Palette.text3)
                            }
                        }
                    }
                    NavigationLink {
                        WindowsHostControls()
                    } label: {
                        Label("Windows host control", systemImage: "power")
                    }
                } header: {
                    SectionLabel(text: "Server")
                }
                .textCase(nil)
                .listRowBackground(Palette.raised)
                .listRowSeparatorTint(Palette.separator)
                Section {
                    pickerRow("Live preview", value: previewLabel, selection: Binding(
                        get: { model.settings.previewMethod },
                        set: { model.settings.previewMethod = $0 }
                    )) {
                        Text("Automatic").tag(PreviewMethod.auto)
                        Text("Fast color").tag(PreviewMethod.latent2rgb)
                        Text("Sharp (TAESD)").tag(PreviewMethod.taesd)
                        Text("Off").tag(PreviewMethod.none)
                    }
                    pickerRow("Image outputs", value: outputLabel, selection: Binding(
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
                    .tint(Palette.accent)
                } header: {
                    SectionLabel(text: "Generation")
                }
                .textCase(nil)
                .listRowBackground(Palette.raised)
                .listRowSeparatorTint(Palette.separator)
                Section {
                    Toggle("Notify when a run finishes", isOn: Binding(
                        get: { model.settings.notifyWhenDone },
                        set: {
                            model.settings.notifyWhenDone = $0
                            if $0 { Task { await model.notifier.requestAuthorization() } }
                        }
                    ))
                    .tint(Palette.accent)
                } header: {
                    SectionLabel(text: "Notifications")
                } footer: {
                    Text("Works for runs that finish shortly after you leave the app, while iOS still lets it run. Later ones show up when you come back.")
                        .font(.studio(.footnote))
                        .foregroundStyle(Palette.text3)
                }
                .textCase(nil)
                .listRowBackground(Palette.raised)
                .listRowSeparatorTint(Palette.separator)
                Section {
                    Toggle("Tag suggestions", isOn: Binding(
                        get: { model.settings.tagSuggestions },
                        set: {
                            model.settings.tagSuggestions = $0
                            if $0 { Task { await model.loadTags() } }
                        }
                    ))
                    .tint(Palette.accent)
                    Picker("Insert tags with", selection: Binding(
                        get: { model.settings.tagStyle },
                        set: { model.settings.tagStyle = $0 }
                    )) {
                        Text("Spaces").tag(TagStyle.spaces)
                        Text("Underscores").tag(TagStyle.underscores)
                    }
                    .pickerStyle(.segmented)
                    if model.settings.tagSuggestions {
                        switch model.tagAvailability {
                        case .loading:
                            Text("Loading Danbooru tags…")
                                .font(.studio(.footnote))
                                .foregroundStyle(Palette.text3)
                        case .unavailable, .failed:
                            VStack(alignment: .leading, spacing: 8) {
                                Text(model.tagAvailability == .unavailable
                                     ? "This server doesn't provide Danbooru tags."
                                     : "Couldn't load Danbooru tags.")
                                    .font(.studio(.footnote))
                                    .foregroundStyle(Palette.text2)
                                Button("Retry tags") { Task { await model.loadTags() } }
                                    .tint(Palette.accentText)
                            }
                        case .idle, .ready:
                            EmptyView()
                        }
                    }
                } header: {
                    SectionLabel(text: "Prompt")
                }
                .textCase(nil)
                .listRowBackground(Palette.raised)
                .listRowSeparatorTint(Palette.separator)
            }
            .foregroundStyle(Palette.text1)
            .scrollContentBackground(.hidden)
            .background(Palette.ground)
            .navigationTitle("Settings")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .principal) {
                    Text("Settings").font(.displayM).accessibilityAddTraits(.isHeader)
                }
            }
            .sheet(isPresented: $showsServers) {
                ConnectView(model: model, fullScreen: false)
            }
        }
    }

    private var previewLabel: String {
        switch model.settings.previewMethod {
        case .auto: "Automatic"
        case .latent2rgb: "Fast color"
        case .taesd: "Sharp (TAESD)"
        case .none: "Off"
        }
    }

    private var outputLabel: String {
        switch model.settings.outputMode {
        case .workflow: "Follow the workflow"
        case .save: "Always save"
        case .preview: "Preview only"
        }
    }

    @ViewBuilder
    private func pickerRow<Selection: Hashable, Options: View>(
        _ title: String, value: String, selection: Binding<Selection>, @ViewBuilder options: () -> Options
    ) -> some View {
        if dynamicTypeSize.isAccessibilitySize {
            ViewThatFits(in: .horizontal) {
                HStack {
                    Text(title).fixedSize()
                    Spacer()
                    Picker(title, selection: selection, content: options)
                        .labelsHidden()
                        .fixedSize()
                }
                VStack(alignment: .leading, spacing: 8) {
                    Text(title)
                    Menu {
                        Picker(title, selection: selection, content: options)
                    } label: {
                        HStack(alignment: .firstTextBaseline) {
                            Text(value)
                                .multilineTextAlignment(.leading)
                                .fixedSize(horizontal: false, vertical: true)
                            Image(systemName: "chevron.up.chevron.down")
                                .imageScale(.small)
                        }
                    }
                    .accessibilityLabel(title)
                    .accessibilityValue(value)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
        } else {
            Picker(title, selection: selection, content: options)
        }
    }

    @ViewBuilder
    private func valueRow<Value: View>(_ title: String, @ViewBuilder value: () -> Value) -> some View {
        valueRowContent(title, value: value)
            // The separator starts under the title, not under a trailing label.
            .alignmentGuide(.listRowSeparatorLeading) { $0[.leading] }
    }

    @ViewBuilder
    private func valueRowContent<Value: View>(_ title: String, @ViewBuilder value: () -> Value) -> some View {
        if dynamicTypeSize.isAccessibilitySize {
            ViewThatFits(in: .horizontal) {
                HStack {
                    Text(title)
                        .foregroundStyle(Palette.text1)
                        .fixedSize()
                    Spacer()
                    value()
                        .labelStyle(.titleAndIcon)
                        .lineLimit(1)
                        .fixedSize()
                }
                VStack(alignment: .leading, spacing: 8) {
                    Text(title).foregroundStyle(Palette.text1)
                    value()
                        .labelStyle(.titleAndIcon)
                        .lineLimit(1)
                        .fixedSize(horizontal: false, vertical: true)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
        } else {
            HStack {
                Text(title).foregroundStyle(Palette.text1)
                Spacer()
                value()
                    .lineLimit(1)
            }
        }
    }
}
