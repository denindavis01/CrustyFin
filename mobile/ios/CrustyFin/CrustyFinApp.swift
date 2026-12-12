import SwiftUI

@main
struct CrustyFinMobileApp: App {
    var body: some Scene {
        WindowGroup {
            RootView()
                .preferredColorScheme(.dark)
        }
    }
}

struct RootView: View {
    @StateObject private var model = AppViewModel()

    var body: some View {
        Group {
            if model.startupLoading {
                ProgressView("Restoring your session")
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .background(Color(red: 0.05, green: 0.05, blue: 0.06))
            } else if model.session == nil {
                LoginView()
            } else {
                NavigationStack(path: $model.path) {
                    HomeView()
                        .navigationDestination(for: Route.self) { route in
                            switch route {
                            case .library(let library):
                                LibraryViewScreen(library: library)
                            case .details(let item):
                                DetailsView(item: item)
                            case .player(let playback):
                                PlaybackView(playback: playback)
                            }
                        }
                }
            }
        }
        .environmentObject(model)
        .alert("CrustyFin", isPresented: Binding(
            get: { model.errorMessage != nil },
            set: { if !$0 { model.errorMessage = nil } }
        )) {
            Button("OK") { model.errorMessage = nil }
        } message: {
            Text(model.errorMessage ?? "Something went wrong")
        }
    }
}

struct LoginView: View {
    @EnvironmentObject private var model: AppViewModel
    @State private var serverUrl = ""
    @State private var username = ""
    @State private var password = ""

    var body: some View {
        VStack(spacing: 18) {
            Spacer()
            Text("CrustyFin")
                .font(.system(size: 44, weight: .black, design: .rounded))
                .foregroundStyle(Color(red: 0.64, green: 0.9, blue: 0.21))
            Text("Native Jellyfin for iOS")
                .foregroundStyle(.secondary)
                .padding(.bottom, 22)
            TextField("Server URL", text: $serverUrl, prompt: Text("http://192.168.1.10:8096"))
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .keyboardType(.URL)
                .textFieldStyle(.roundedBorder)
            TextField("Username", text: $username)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .textFieldStyle(.roundedBorder)
            SecureField("Password", text: $password)
                .textFieldStyle(.roundedBorder)
            Button {
                model.login(serverUrl: serverUrl, username: username, password: password)
            } label: {
                Text(model.loginLoading ? "Connecting" : "Sign in")
                    .fontWeight(.bold)
                    .frame(maxWidth: .infinity)
            }
            .buttonStyle(.borderedProminent)
            .tint(Color(red: 0.64, green: 0.9, blue: 0.21))
            .disabled(serverUrl.isEmpty || username.isEmpty || model.loginLoading)
            Spacer()
        }
        .padding(28)
        .background(Color(red: 0.05, green: 0.05, blue: 0.06))
    }
}
