import SwiftUI

struct WindowsHostControls: View {
    @State private var enrollment: WindowsHostEnrollment?
    @State private var address = ""
    @State private var token = ""
    @State private var status: WindowsHostClient.State?
    @State private var busy = false
    @State private var confirmStop = false
    @State private var problem: String?

    var body: some View {
        Form {
            if let enrollment {
                Section("Controller") {
                    Text(enrollment.origin.absoluteString)
                        .font(.footnote.monospaced())
                        .foregroundStyle(Palette.text2)
                    LabeledContent("Server status", value: status?.label ?? "Unknown")
                    Button("Check status") { perform(.status, with: enrollment) }
                    Button("Start server") { perform(.start, with: enrollment) }
                    Button("Stop server", role: .destructive) { confirmStop = true }
                    if busy {
                        ProgressView("Waiting for controller")
                    }
                }
                Section {
                    Button("Remove enrollment", role: .destructive) {
                        updateEnrollment {
                            try WindowsHostEnrollment.remove()
                            self.enrollment = nil
                            status = nil
                        }
                    }
                }
            } else {
                Section {
                    TextField("HTTPS controller address", text: $address)
                        .keyboardType(.URL)
                        .textContentType(.URL)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                    SecureField("Device credential", text: $token)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                    Button("Save enrollment") {
                        updateEnrollment {
                            let enrolled = try WindowsHostEnrollment(address: address, token: token)
                            try enrolled.save()
                            enrollment = enrolled
                            address = ""
                            token = ""
                        }
                    }
                    .disabled(address.isEmpty || token.isEmpty)
                } footer: {
                    Text("Use the separate HTTPS address and device credential from your Windows controller operator.")
                }
            }
            if let problem {
                Section {
                    Text(problem).foregroundStyle(Palette.fault)
                }
            }
        }
        .scrollContentBackground(.hidden)
        .background(Palette.ground)
        .navigationTitle("Windows host control")
        .navigationBarTitleDisplayMode(.inline)
        .disabled(busy)
        .task {
            updateEnrollment { enrollment = try WindowsHostEnrollment.load() }
        }
        .confirmationDialog("Stop the ComfyUI server?", isPresented: $confirmStop, titleVisibility: .visible) {
            Button("Stop server", role: .destructive) {
                if let enrollment { perform(.stop, with: enrollment) }
            }
        } message: {
            Text("Pause submissions from other clients first. The controller refuses to stop while jobs are running or queued.")
        }
    }

    private func updateEnrollment(_ update: () throws -> Void) {
        problem = nil
        do {
            try update()
        } catch {
            problem = error.localizedDescription
        }
    }

    private func perform(_ action: WindowsHostClient.Action, with enrollment: WindowsHostEnrollment) {
        guard !busy else { return }
        busy = true
        status = nil
        problem = nil
        Task {
            defer { busy = false }
            do {
                status = try await WindowsHostClient(enrollment: enrollment).perform(action)
            } catch {
                problem = error.localizedDescription
            }
        }
    }
}
