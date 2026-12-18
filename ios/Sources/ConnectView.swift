import SwiftUI

// MARK: - App entry (design spec section 4.1)

@main
struct ComfyStudioApp: App {
    @State private var model = ComfyStudioApp.makeModel()
    @Environment(\.scenePhase) private var scenePhase

    var body: some Scene {
        WindowGroup {
            Group {
                if model.serverURL.isEmpty {
                    ConnectView(model: model, fullScreen: true)
                } else {
                    MainTabs(model: model)
                }
            }
            .studioRoot()
        }
        .onChange(of: scenePhase) { _, phase in
            #if DEBUG
            if CreateDemo.enabled { return }
            #endif
            switch phase {
            case .background: model.didEnterBackground()
            case .active: Task { await model.didBecomeActive() }
            default: break
            }
        }
    }
}

extension ComfyStudioApp {
    @MainActor
    static func makeModel() -> StudioModel {
        #if DEBUG
        if CreateDemo.enabled { return CreateDemo.makeModel() }
        #endif
        return StudioModel(settings: SettingsStore.load())
    }
}

struct MainTabs: View {
    @State var model: StudioModel

    var body: some View {
        tabs
            .environment(model)
            // A saved server reconnects on launch instead of waiting for a tap.
            .task {
                if model.connection == .offline, !model.serverURL.isEmpty { await model.connect() }
            }
    }

    @ViewBuilder
    private var tabs: some View {
        let tabs = TabView(selection: $model.selectedTab) {
            Tab("Create", systemImage: "sparkles", value: 0) {
                StudioView(model: model)
            }
            Tab("Gallery", systemImage: "photo.on.rectangle.angled", value: 1) {
                GalleryView(model: model)
            }
            Tab("Settings", systemImage: "gearshape", value: 2) {
                SettingsView(model: model)
            }
        }
        if #available(iOS 26.1, *) {
            tabs.tabViewBottomAccessory(isEnabled: developing) {
                DevelopingAccessory(model: model)
            }
        } else {
            // iOS 26.0 has no way to disable the accessory, so it is left out there.
            tabs
        }
    }

    /// The preview follows you out of Studio while a run is active (spec section 5.5).
    private var developing: Bool { model.isRunning && model.selectedTab != 0 }
}

/// Compact live preview in the tab bar accessory: thumb, step count and progress line.
private struct DevelopingAccessory: View {
    @Bindable var model: StudioModel

    var body: some View {
        Button {
            model.selectedTab = 0
        } label: {
            HStack(spacing: 10) {
                thumbnail
                VStack(alignment: .leading, spacing: 1) {
                    Text("Generating")
                        .font(.studio(.footnote, strong: true))
                        .foregroundStyle(Palette.text1)
                    Text(stepText)
                        .font(.studio(.footnote).monospacedDigit())
                        .foregroundStyle(Palette.text3)
                }
                Spacer(minLength: 0)
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 8)
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .overlay(alignment: .bottom) { progressLine }
        .accessibilityLabel("Generating, \(stepText)")
        .accessibilityHint("Opens Create")
    }

    @ViewBuilder
    private var thumbnail: some View {
        Group {
            if let image = model.latestImage {
                Image(uiImage: image).resizable().aspectRatio(contentMode: .fill)
            } else {
                Palette.well
            }
        }
        .frame(width: 32, height: 32)
        .clipShape(.rect(cornerRadius: 8, style: .continuous))
        .overlay {
            if model.latestImage == nil {
                Image(systemName: "sparkle")
                    .font(.system(size: 14))
                    .foregroundStyle(Palette.accentSoft)
            }
        }
    }

    private var progressLine: some View {
        GeometryReader { proxy in
            ZStack(alignment: .leading) {
                Capsule().fill(Palette.fill2)
                Capsule().fill(Palette.accentSoft).frame(width: proxy.size.width * min(max(model.progress, 0), 1))
            }
        }
        .frame(height: 2)
        .padding(.horizontal, 12)
    }

    private var stepText: String {
        model.progressMax > 0 ? "\(Int(model.progressValue)) of \(Int(model.progressMax))" : "Waiting"
    }
}

// MARK: - Connect (design spec section 4.2)

struct ConnectView: View {
    @Bindable var model: StudioModel
    var fullScreen: Bool
    @Environment(\.dismiss) private var dismiss
    @Environment(\.colorSchemeContrast) private var contrast
    @GestureState private var connectPressed = false
    @State private var address = ""
    @State private var name = ""
    @State private var testing = false
    @State private var testTask: Task<Void, Never>?
    /// The checks passed and the studio is loading; too late to cancel.
    @State private var committing = false
    @State private var autoConnectStarted = false
    @State private var checks: [CheckState] = [.waiting, .waiting, .waiting]

    enum CheckState: Equatable { case waiting, checking, ok(String), failed(String), skipped }

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 16) {
                    if fullScreen {
                        // The desktop first screen's band of accent dots above the question.
                        DitherField(look: .band)
                            .frame(height: 96)
                            .padding(.horizontal, -20)
                            .padding(.top, -12)
                        VStack(alignment: .leading, spacing: 8) {
                            StudioMark()
                                .frame(width: 44, height: 44)
                            Text("Connect to your studio")
                                .font(.displayL)
                                .foregroundStyle(Palette.text1)
                            Text("Enter the address of your ComfyUI server. Over Tailscale it looks like 100.x.y.z:8188.")
                                .font(.studio(.body))
                                .foregroundStyle(Palette.text2)
                        }
                        .padding(.bottom, 8)
                    }
                    Card {
                        VStack(alignment: .leading, spacing: 12) {
                            HStack(spacing: 8) {
                                Image(systemName: "server.rack").foregroundStyle(Palette.text3)
                                TextField("Server address", text: $address, prompt: Text("100.x.x.x:8188").foregroundStyle(Palette.text3))
                                    .font(.technical)
                                    .keyboardType(.URL)
                                    .textInputAutocapitalization(.never)
                                    .autocorrectionDisabled()
                                    .submitLabel(.go)
                                    .onSubmit { startOrCancel() }
                                if !address.isEmpty {
                                    Button {
                                        address = ""
                                    } label: {
                                        Image(systemName: "xmark.circle.fill").foregroundStyle(Palette.text4)
                                    }
                                }
                            }
                            TextField("Name", text: $name, prompt: Text(hostPlaceholder).foregroundStyle(Palette.text3))
                                .font(.studio(.body))
                        }
                    }
                    Button {
                        startOrCancel()
                    } label: {
                        HStack {
                            Spacer()
                            Text(testing ? "Cancel" : "Connect")
                                .font(.studio(.headline))
                                .foregroundStyle(testing ? Palette.text1 : (canConnect ? Palette.onAccent : Palette.text3))
                            Spacer()
                        }
                        .frame(height: 52)
                        .background(
                            testing ? Palette.ground : (canConnect ? (connectPressed ? Palette.accentPressed : Palette.accent) : Palette.fill2),
                            in: .capsule
                        )
                    }
                    .buttonStyle(.plain)
                    .scaleEffect(connectPressed && canConnect && !testing ? 0.98 : 1)
                    .animation(.easeOut(duration: Motion.fast), value: connectPressed)
                    .simultaneousGesture(
                        DragGesture(minimumDistance: 0)
                            .updating($connectPressed) { _, pressed, _ in pressed = true }
                    )
                    .disabled((!canConnect && !testing) || committing)
                    if fullScreen {
                        NavigationLink {
                            WindowsHostControls()
                        } label: {
                            Label("Windows host control", systemImage: "power")
                        }
                    }
                    if testing || checks.contains(where: { $0 != .waiting }) {
                        VStack(spacing: 0) {
                            checkRow(0, title: "Device network", detail: "Your iPhone has a network path", symbol: "wifi")
                            Divider().overlay(Palette.separator)
                            checkRow(1, title: "Server port", detail: "Something answers on the port", symbol: "cable.connector")
                            Divider().overlay(Palette.separator)
                            checkRow(2, title: "ComfyUI API", detail: "The server speaks ComfyUI", symbol: "curlybraces")
                        }
                        .background(Palette.raised, in: .rect(cornerRadius: 16, style: .continuous))
                        .overlay {
                            RoundedRectangle(cornerRadius: 16, style: .continuous)
                                .strokeBorder(contrast == .increased ? Palette.separatorStrong : Palette.separator,
                                              lineWidth: contrast == .increased ? 1 : 0.5)
                        }
                    }
                }
                .padding(20)
            }
            .scrollContentBackground(.hidden)
            .background(Palette.ground)
            .navigationTitle(fullScreen ? "" : "Servers")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                if !fullScreen {
                    ToolbarItem(placement: .principal) {
                        Text("Servers").font(.displayM).accessibilityAddTraits(.isHeader)
                    }
                    ToolbarItem(placement: .cancellationAction) {
                        Button("Done") { dismiss() }
                    }
                }
            }
        }
        .presentationBackground(Palette.ground)
        .onAppear {
            if address.isEmpty {
                address = model.serverURL
                name = model.serverName
            }
            #if DEBUG
            // Simulator test hooks: launch with SIMCTL_CHILD_SIM_COMFY_* to connect and run unattended.
            let env = ProcessInfo.processInfo.environment
            if let tab = env["SIM_COMFY_TAB"].flatMap(Int.init), (0...2).contains(tab) {
                model.selectedTab = tab
            }
            if let injected = env["SIM_COMFY_SERVER"], !injected.isEmpty {
                address = injected
            }
            if env["SIM_COMFY_AUTOCONNECT"] == "1", canConnect, !testing, !autoConnectStarted {
                autoConnectStarted = true
                startOrCancel()
                if env["SIM_COMFY_AUTOGENERATE"] == "1" {
                    Task {
                        NSLog("ComfySocket: autogen task scheduled")
                        for _ in 0..<60 {
                            try? await Task.sleep(for: .seconds(1))
                            if model.connection == .connected, model.workflow != nil { break }
                        }
                        NSLog("ComfySocket: autogen fired, connection=\(model.connection.rawValue), workflow=\(model.workflow != nil)")
                        if model.connection == .connected, model.workflow != nil {
                            await model.generate()
                        }
                    }
                }
            }
            #endif
        }
    }

    var hostPlaceholder: String {
        URL(string: address)?.host() ?? address
    }

    var canConnect: Bool {
        !address.trimmingCharacters(in: .whitespaces).isEmpty
    }

    /// Connect starts the checks; Cancel stops them, so a wrong address never has to time out.
    func startOrCancel() {
        if testing {
            testTask?.cancel()
            testTask = nil
            testing = false
            checks = [.waiting, .waiting, .waiting]
            return
        }
        // Out of the way, so the checks and their result are in view.
        dismissKeyboard()
        testTask = Task { await test() }
    }

    func test() async {
        testing = true
        checks = [.checking, .waiting, .waiting]
        // 1. Network path: reachability of the host via the stats call chain below.
        do {
            let normalized = try ComfyClient.normalizeServer(
                address.contains("://") ? address : "http://\(address)"
            ).absoluteString
            let client = try ComfyClient(server: normalized)
            checks[0] = .ok("Reached")
            // 2. Port check is implicit in the first request.
            checks[1] = .checking
            let stats = try await client.systemStats()
            try Task.checkCancellation()
            let port = client.server.port(forScheme: client.server.scheme ?? "http") ?? 8188
            checks[1] = .ok("Port \(port) is open")
            checks[2] = .checking
            let gpu = stats.devices?.count ?? 0
            let version = stats.system?.comfyuiVersion ?? "ComfyUI"
            checks[2] = .ok("\(version), \(gpu) GPU\(gpu == 1 ? "" : "s")")
            try Task.checkCancellation()
            committing = true
            defer { committing = false }
            model.serverURL = normalized
            if !name.isEmpty {
                model.settings.profiles[0].name = name
            }
            model.settings.profiles[0].url = normalized
            await model.connect()
            if model.connection == .connected {
                dismiss()
            }
        } catch {
            // Cancel already put the checks back.
            if Task.isCancelled { return }
            let message = (error as? ComfyError)?.errorDescription ?? error.localizedDescription
            if checks[0] == .checking { checks[0] = .failed(message) }
            else if checks[1] == .checking { checks[1] = .failed(message) }
            else if checks[2] == .checking { checks[2] = .failed(message) }
            checks = checks.map { state in state == .waiting ? .skipped : state }
        }
        // A cancelled check must not end a new one started after it.
        if !Task.isCancelled { testing = false }
    }

    @ViewBuilder
    func checkRow(_ index: Int, title: String, detail: String, symbol: String) -> some View {
        HStack(spacing: 12) {
            Group {
                switch checks[index] {
                case .waiting:
                    Image(systemName: "circle").foregroundStyle(Palette.text4)
                case .checking:
                    ProgressView()
                case .ok:
                    Image(systemName: "checkmark.circle.fill").foregroundStyle(Palette.ok)
                case .failed:
                    Image(systemName: "xmark.circle.fill").foregroundStyle(Palette.fault)
                case .skipped:
                    Image(systemName: "minus.circle").foregroundStyle(Palette.text4)
                }
            }
            .frame(width: 28)
            VStack(alignment: .leading, spacing: 2) {
                Text(title).font(.studio(.body)).foregroundStyle(Palette.text1)
                switch checks[index] {
                case .ok(let result):
                    Text(result).font(.studio(.footnote)).foregroundStyle(Palette.text3)
                case .failed(let cause):
                    Text(cause).font(.studio(.footnote)).foregroundStyle(Palette.fault)
                default:
                    Text(detail).font(.studio(.footnote)).foregroundStyle(Palette.text3)
                }
            }
            Spacer()
        }
        .padding(16)
    }
}

extension URL {
    func port(forScheme scheme: String) -> Int? {
        if let port { return port }
        return scheme == "https" ? 443 : 80
    }
}
