import AppKit
import Combine
import SwiftUI
import qTranslateCore

/// Content of the SwiftUI `Settings` scene: toolbar tabs (Liquid Glass on macOS 26+).
struct SettingsSceneView: View {
    @ObservedObject var settings: SettingsStore
    @ObservedObject var coordinator: AppCoordinator

    var body: some View {
        TabView {
            GeneralSettingsView(settings: settings, coordinator: coordinator)
                .tabItem { Label("General", systemImage: "gearshape") }
            ProviderSettingsView(settings: settings)
                .tabItem { Label("Provider", systemImage: "key") }
        }
        .frame(width: 560, height: 460)
    }
}

// MARK: - General

private struct GeneralSettingsView: View {
    @ObservedObject var settings: SettingsStore
    @ObservedObject var coordinator: AppCoordinator
    @State private var axTrusted = AccessibilityPermission.isTrusted
    private let timer = Timer.publish(every: 1.5, on: .main, in: .common).autoconnect()

    /// "0.1.0" from the bundle's Info.plist; "dev" when run outside an .app bundle.
    static var versionString: String {
        Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? "dev"
    }

    var body: some View {
        Form {
            Section {
                Picker("Translate into", selection: $settings.primaryLanguageID) {
                    ForEach(Language.all) { Text($0.displayName).tag($0.id) }
                }
            } header: {
                Text("Languages")
            } footer: {
                Text("The source language is detected automatically. Text already in this language is translated into English (or Vietnamese if English is selected).")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }

            Section("Shortcut") {
                LabeledContent("Translate selection") {
                    HotkeyRecorder(hotkey: $settings.hotkey)
                }
                if !coordinator.hotkeyRegistered {
                    Text("This shortcut could not be registered — another app may be using it. Pick a different one.")
                        .font(.caption)
                        .foregroundStyle(.red)
                }
            }

            Section("System") {
                Toggle("Launch qTranslate at login", isOn: Binding(
                    get: { settings.launchAtLogin },
                    set: { settings.launchAtLogin = $0 }
                ))
                LabeledContent("Accessibility access") {
                    HStack {
                        Image(systemName: axTrusted ? "checkmark.circle.fill" : "xmark.circle.fill")
                            .foregroundStyle(axTrusted ? .green : .red)
                        Text(axTrusted ? "Granted" : "Not granted")
                        if !axTrusted {
                            Button("Open System Settings") { AccessibilityPermission.openSystemSettings() }
                        }
                    }
                }
            }

            Section {
                LabeledContent("Version", value: Self.versionString)
                Link("GitHub repository", destination: URL(string: "https://github.com/phuongbv00/qtranslate")!)
            }
        }
        .formStyle(.grouped)
        .onReceive(timer) { _ in axTrusted = AccessibilityPermission.isTrusted }
    }
}

/// Click, then press the new shortcut (must include ⌘, ⌥ or ⌃). Esc cancels.
private struct HotkeyRecorder: View {
    @Binding var hotkey: Hotkey
    @State private var recording = false
    @State private var monitor: Any?

    var body: some View {
        Button(recording ? "Press shortcut…" : hotkey.displayString) {
            recording ? stop() : startRecording()
        }
        .font(.system(.body, design: .rounded).monospaced())
        .onDisappear { stop() }
    }

    private func startRecording() {
        recording = true
        HotkeyManager.shared.unregister() // so the current combo can be re-recorded
        monitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { event in
            if event.keyCode == 53 { // Esc
                stop()
                return nil
            }
            if let newHotkey = Hotkey(event: event) {
                hotkey = newHotkey
                stop()
                return nil
            }
            return event
        }
    }

    private func stop() {
        if let monitor { NSEvent.removeMonitor(monitor) }
        monitor = nil
        if recording {
            recording = false
            HotkeyManager.shared.register(hotkey)
        }
    }
}

// MARK: - Provider

private struct ProviderSettingsView: View {
    @ObservedObject var settings: SettingsStore
    @State private var testState: TestState = .idle

    enum TestState: Equatable {
        case idle, running, success(String), failure(String)
    }

    var body: some View {
        Form {
            Picker("Provider", selection: $settings.provider) {
                ForEach(ProviderKind.allCases) { Text($0.label).tag($0) }
            }
            .pickerStyle(.segmented)

            switch settings.provider {
            case .claude: claudeSection
            case .openAICompatible: openAISection
            }

            Section {
                HStack {
                    Button("Test connection") { runTest() }
                        .disabled(testState == .running)
                    switch testState {
                    case .idle: EmptyView()
                    case .running: ProgressView().controlSize(.small)
                    case .success(let text):
                        Label(text, systemImage: "checkmark.circle.fill").foregroundStyle(.green)
                    case .failure(let text):
                        Label(text, systemImage: "xmark.circle.fill").foregroundStyle(.red)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                }
            }
        }
        .formStyle(.grouped)
        .onChange(of: settings.provider) { _, _ in testState = .idle }
    }

    private var claudeSection: some View {
        Section {
            SecureField("API key", text: $settings.claudeAPIKey, prompt: Text("sk-ant-…"))
            HStack {
                TextField("Model", text: $settings.claudeModel)
                Menu("Presets") {
                    ForEach(ClaudeProvider.presetModels, id: \.id) { preset in
                        Button(preset.label) { settings.claudeModel = preset.id }
                    }
                }
                .fixedSize()
            }
        } header: {
            Text("Claude")
        } footer: {
            Text("Get an API key at console.anthropic.com → API Keys. Keys are stored in the macOS Keychain.")
                .font(.caption)
                .foregroundStyle(.secondary)
        }
    }

    private var openAISection: some View {
        Section {
            TextField("Base URL", text: $settings.openAIBaseURL, prompt: Text(OpenAICompatibleProvider.defaultBaseURL))
            SecureField("API key", text: $settings.openAIAPIKey, prompt: Text("Leave empty if the server needs none (e.g. Ollama)"))
            TextField("Model", text: $settings.openAIModel)
        } header: {
            Text("OpenAI-compatible")
        } footer: {
            Text("Examples: OpenAI https://api.openai.com/v1 · OpenRouter https://openrouter.ai/api/v1 · Ollama http://localhost:11434/v1")
                .font(.caption)
                .foregroundStyle(.secondary)
        }
    }

    private func runTest() {
        testState = .running
        let provider = settings.makeProvider()
        Task {
            do {
                let reply = try await provider.complete(
                    system: "Reply with exactly the word OK.",
                    userText: "ping"
                )
                let trimmed = reply.trimmingCharacters(in: .whitespacesAndNewlines)
                testState = .success("Connected" + (trimmed.isEmpty ? "" : " — \"\(trimmed.prefix(40))\""))
            } catch {
                testState = .failure((error as? LocalizedError)?.errorDescription ?? error.localizedDescription)
            }
        }
    }
}
