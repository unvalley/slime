import AppKit
import SwiftUI

@MainActor
final class SettingsModel: ObservableObject {
    @Published var dictionary: [UserDictionaryEntry] = []
    @Published var history: [InputHistoryEntry] = []
    @Published var reading = ""
    @Published var surface = ""
    @Published var dictionaryQuery = ""
    @Published var historyQuery = ""
    @Published var installedDictionaryPacks: [InstalledDictionaryPack] = []
    @Published var dictionaryPackLoadIssues: [DictionaryPackLoadIssue] = []
    @Published var errorMessage: String?
    @Published var noticeMessage: String?

    private let store = UserDataStore.shared
    private var dictionaryBase: Data?
    private var historyBase: Data?

    init() {
        reloadDictionary()
        reloadHistory()
        reloadInstalledDictionaryPacks(notifyEngine: false)
    }

    var liveConversion: Bool {
        get { IMEPreferences.liveConversion }
        set {
            objectWillChange.send()
            IMEPreferences.liveConversion = newValue
        }
    }

    var historyCompletion: Bool {
        get { IMEPreferences.historyCompletion }
        set {
            objectWillChange.send()
            IMEPreferences.historyCompletion = newValue
        }
    }

    var historyLearning: Bool {
        get { IMEPreferences.historyLearning }
        set {
            objectWillChange.send()
            IMEPreferences.historyLearning = newValue
        }
    }

    var typoCorrectionEnabled: Bool {
        get { IMEPreferences.typoCorrectionEnabled }
        set {
            objectWillChange.send()
            IMEPreferences.typoCorrectionEnabled = newValue
        }
    }

    func isDateCandidateFormatEnabled(_ format: DateCandidateFormat) -> Bool {
        IMEPreferences.dateCandidateFormats & format.rawValue != 0
    }

    func setDateCandidateFormat(_ format: DateCandidateFormat, enabled: Bool) {
        objectWillChange.send()
        if enabled {
            IMEPreferences.dateCandidateFormats |= format.rawValue
        } else {
            IMEPreferences.dateCandidateFormats &= ~format.rawValue
        }
    }

    func isDictionaryPackEnabled(_ mask: UInt32) -> Bool {
        IMEPreferences.dictionaryPacks & mask != 0
    }

    func setDictionaryPack(_ mask: UInt32, enabled: Bool) {
        objectWillChange.send()
        if enabled {
            IMEPreferences.dictionaryPacks |= mask
        } else {
            IMEPreferences.dictionaryPacks &= ~mask
        }
    }

    func reloadInstalledDictionaryPacks(notifyEngine: Bool = true) {
        do {
            let catalog = try InstalledDictionaryPackBridge.catalogLoader()
            installedDictionaryPacks = catalog.packs
            dictionaryPackLoadIssues = catalog.errors
            if notifyEngine {
                NotificationCenter.default.post(name: .unvalleyUserDataDidChange, object: nil)
            }
        } catch {
            installedDictionaryPacks = []
            dictionaryPackLoadIssues = [
                DictionaryPackLoadIssue(
                    file: "dictionary-packs",
                    message: error.localizedDescription
                ),
            ]
        }
    }

    var filteredDictionary: [UserDictionaryEntry] {
        let query = dictionaryQuery.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !query.isEmpty else { return dictionary }
        return dictionary.filter {
            $0.reading.localizedStandardContains(query)
                || $0.surface.localizedStandardContains(query)
        }
    }

    var filteredHistory: [InputHistoryEntry] {
        let query = historyQuery.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !query.isEmpty else { return history }
        return history.filter {
            $0.reading.localizedStandardContains(query)
                || $0.surface.localizedStandardContains(query)
        }
    }

    var lowValueHistoryCount: Int {
        history.lazy.filter { !$0.isUsefulForCompletion }.count
    }

    func addDictionaryEntry() {
        let normalizedReading = normalizedDictionaryReading(reading)
        let normalizedSurface = surface.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !normalizedReading.isEmpty, !normalizedSurface.isEmpty else {
            errorMessage = UserDataStoreError.invalidEntry.localizedDescription
            return
        }
        guard !dictionary.contains(where: {
            $0.reading == normalizedReading && $0.surface == normalizedSurface
        }) else {
            reading = ""
            surface = ""
            return
        }

        dictionary.append(UserDictionaryEntry(
            reading: normalizedReading,
            surface: normalizedSurface
        ))
        if persistDictionary() {
            reading = ""
            surface = ""
        }
    }

    func removeDictionaryEntry(_ entry: UserDictionaryEntry) {
        let previous = dictionary
        dictionary.removeAll { $0.id == entry.id }
        if !persistDictionary() {
            dictionary = previous
        }
    }

    func reloadDictionary() {
        do {
            let snapshot = try store.loadDictionary()
            dictionary = snapshot.entries
            dictionaryBase = snapshot.base
            errorMessage = nil
            noticeMessage = nil
            NotificationCenter.default.post(name: .unvalleyUserDataDidChange, object: nil)
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    func reloadHistory() {
        do {
            let snapshot = try store.loadHistorySnapshot()
            history = snapshot.entries
            historyBase = snapshot.base
            errorMessage = nil
            noticeMessage = nil
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    func clearHistory() {
        do {
            historyBase = try store.clearHistory(replacing: historyBase)
            history = []
            errorMessage = nil
            noticeMessage = "入力履歴を消去しました。"
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    func removeHistoryEntry(_ entry: InputHistoryEntry) {
        do {
            historyBase = try store.removeHistoryEntry(
                entry,
                from: history,
                replacing: historyBase
            )
            history.removeAll { $0.id == entry.id }
            errorMessage = nil
            noticeMessage = "「\(entry.surface)」を履歴から削除しました。"
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    func compactHistory() {
        let removedCount = lowValueHistoryCount
        guard removedCount > 0 else { return }
        do {
            historyBase = try store.compactHistory(history, replacing: historyBase)
            history.removeAll { !$0.isUsefulForCompletion }
            errorMessage = nil
            noticeMessage = "補完に使われない履歴を\(removedCount)件削除しました。"
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    func importDictionary() {
        let panel = NSOpenPanel()
        panel.title = "辞書を読み込む"
        panel.message = "タブ区切りテキスト、CSV、またはMacのユーザ辞書を選択してください。"
        panel.allowsMultipleSelection = false
        panel.canChooseDirectories = false
        guard panel.runModal() == .OK, let url = panel.url else { return }

        do {
            let data = try Data(contentsOf: url)
            let result = try DictionaryImporter.parse(
                data: data,
                fileExtension: url.pathExtension
            )
            let existing = Set(dictionary.map { "\($0.reading)\u{0}\($0.surface)" })
            let additions = result.entries.filter {
                !existing.contains("\($0.reading)\u{0}\($0.surface)")
            }
            dictionary.append(contentsOf: additions)
            guard persistDictionary() else {
                dictionary.removeLast(additions.count)
                return
            }
            let ignored = result.skippedCount + result.entries.count - additions.count
            noticeMessage = "\(result.formatName)から\(additions.count)件を追加しました"
                + (ignored > 0 ? "（重複・無効\(ignored)件を除外）。" : "。")
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    func exportDictionary() {
        let panel = NSSavePanel()
        panel.title = "ユーザー辞書を書き出す"
        panel.nameFieldStringValue = "Slime User Dictionary.tsv"
        guard panel.runModal() == .OK, let url = panel.url else { return }

        do {
            try store.dictionaryData(dictionary).write(to: url, options: .atomic)
            errorMessage = nil
            noticeMessage = "\(dictionary.count)件を「\(url.lastPathComponent)」へ書き出しました。"
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    func uninstallSystemApp() {
        do {
            try SystemInstallation.startUninstaller()
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    private func persistDictionary() -> Bool {
        do {
            dictionaryBase = try store.saveDictionary(dictionary, replacing: dictionaryBase)
            errorMessage = nil
            noticeMessage = nil
            return true
        } catch {
            errorMessage = error.localizedDescription
            return false
        }
    }
}

/// Loads the bundled words of the domain dictionaries selected by `mask`.
/// The default returns nothing so this file can build without the Rust
/// engine (settings preview); the app installs the FFI-backed loader at
/// launch.
enum DomainDictionaryCatalog {
    static var loader: (UInt32) throws -> [DomainDictionaryWord] = { _ in [] }
}

enum InstalledDictionaryPackBridge {
    static var catalogLoader: () throws -> InstalledDictionaryPackCatalog = {
        InstalledDictionaryPackCatalog(packs: [], errors: [])
    }
    static var wordsLoader: (String) throws -> [DomainDictionaryWord] = { _ in [] }
}

enum SettingsTab: String, CaseIterable {
    case general, dates, packs, dictionary, history

    var title: String {
        switch self {
        case .general: return "一般"
        case .dates: return "日付候補"
        case .packs: return "分野別・追加辞書"
        case .dictionary: return "ユーザー辞書"
        case .history: return "入力履歴"
        }
    }

    var symbol: String {
        switch self {
        case .general: return "gearshape"
        case .dates: return "calendar"
        case .packs: return "books.vertical.fill"
        case .dictionary: return "character.book.closed.fill"
        case .history: return "clock.arrow.circlepath"
        }
    }

    var tint: Color {
        switch self {
        case .general: return .gray
        case .dates: return .red
        case .packs: return .purple
        case .dictionary: return .blue
        case .history: return .orange
        }
    }

    var terms: String {
        switch self {
        case .general: return "ライブ変換 入力ミス 訂正 補完 学習 履歴 プライバシー アンインストール 予測"
        case .dates: return "きょう 今日 あした 明日 きのう 昨日 " + DateCandidateFormat.allCases.map(\.name).joined(separator: " ")
        case .packs: return "テクノロジー ビジネス クリエイティブ 専門用語 辞書パック"
        case .dictionary: return "登録 単語 追加 読み込み 書き出す インポート エクスポート"
        case .history: return "学習データ 整理 消去 削除"
        }
    }
}

private enum SystemInstallation {
    static let bundlePath = "/Library/Input Methods/Slime.app"

    static var canUninstall: Bool {
        Bundle.main.bundleURL.standardizedFileURL.path == bundlePath
            && FileManager.default.isExecutableFile(atPath: uninstallerURL.path)
    }

    static func startUninstaller() throws {
        guard canUninstall else {
            throw CocoaError(.fileNoSuchFile)
        }
        let process = Process()
        process.executableURL = URL(fileURLWithPath: "/bin/bash")
        process.arguments = [uninstallerURL.path]
        try process.run()
    }

    private static var uninstallerURL: URL {
        Bundle.main.bundleURL
            .appendingPathComponent("Contents/Resources/uninstall-macos-system.sh")
    }
}

struct SettingsRootView: View {
    @StateObject private var model = SettingsModel()
    @State private var selection: SettingsTab
    @State private var back: [SettingsTab] = []
    @State private var forward: [SettingsTab] = []
    @State private var query = ""
    @FocusState private var searching: Bool
    @Environment(\.colorScheme) private var scheme

    init(initialTab: SettingsTab = .general) {
        _selection = State(initialValue: initialTab)
    }

    private var matches: [SettingsTab] {
        let text = query.trimmingCharacters(in: .whitespacesAndNewlines)
        return SettingsTab.allCases.filter { text.isEmpty || ($0.title + " " + $0.terms).localizedStandardContains(text) }
    }

    private func select(_ tab: SettingsTab) {
        if tab != selection {
            back.append(selection)
            forward.removeAll()
            selection = tab
        }
        searching = false
        query = ""
    }

    private var sidebar: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 6) {
                Image(systemName: "magnifyingglass").foregroundStyle(.secondary)
                TextField("設定を検索", text: $query)
                    .textFieldStyle(.plain)
                    .focused($searching)
                    .onSubmit { if let first = matches.first { select(first) } }
                if !query.isEmpty {
                    Button { query = "" } label: {
                        Image(systemName: "xmark.circle.fill").foregroundStyle(.secondary)
                    }.buttonStyle(.plain).accessibilityLabel("検索をクリア")
                }
            }
            .padding(.horizontal, 10)
            .frame(height: 28)
            .background(Color.primary.opacity(0.065), in: Capsule())
            .padding(.bottom, 14)
            if query.isEmpty {
                HStack(spacing: 8) {
                    Text("あ")
                        .font(.system(size: 17, weight: .bold, design: .rounded))
                        .foregroundStyle(.white)
                        .frame(width: 30, height: 30)
                        .background(LinearGradient(colors: [.cyan, .blue], startPoint: .topLeading, endPoint: .bottomTrailing), in: Circle())
                        .accessibilityHidden(true)
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Slime").font(.headline)
                        Text(model.liveConversion ? "ライブ変換オン" : "ライブ変換オフ")
                            .font(.caption).foregroundStyle(.secondary)
                    }
                }
                .padding(.horizontal, 10)
                .padding(.bottom, 20)
            }
            ScrollView {
                VStack(spacing: 2) {
                    ForEach(matches, id: \.self) { tab in
                        Button { select(tab) } label: {
                            HStack(spacing: 8) {
                                Image(systemName: tab.symbol)
                                    .font(.system(size: 12, weight: .medium))
                                    .frame(width: 20, height: 20)
                                    .foregroundStyle(.white)
                                    .background(tab.tint.gradient, in: RoundedRectangle(cornerRadius: 5))
                                Text(tab.title).fontWeight(selection == tab ? .semibold : .regular)
                                Spacer()
                            }
                            .padding(.horizontal, 10)
                            .frame(height: 31)
                            .background(Color.primary.opacity(selection == tab ? 0.075 : 0), in: RoundedRectangle(cornerRadius: 8))
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .accessibilityAddTraits(selection == tab ? .isSelected : [])
                        .padding(.top, tab == .dictionary && query.isEmpty ? 12 : 0)
                    }
                    if matches.isEmpty {
                        Text("一致する設定がありません").font(.callout).foregroundStyle(.secondary).padding(.top, 8)
                    }
                }
            }
        }
        .padding(.horizontal, 10)
        .padding(.top, 64)
        .frame(width: 210)
        .background(scheme == .dark ? Color(white: 0.10) : Color.white)
    }

    private var heading: some View {
        HStack(spacing: 14) {
            HStack(spacing: 0) {
                Button {
                    if let previous = back.popLast() {
                        forward.append(selection)
                        selection = previous
                        query = ""
                    }
                } label: {
                    Image(systemName: "chevron.left").frame(width: 36, height: 32).contentShape(Rectangle())
                }
                .disabled(back.isEmpty).help("戻る").accessibilityLabel("戻る")
                .keyboardShortcut("[", modifiers: .command)
                Divider().frame(height: 16)
                Button {
                    if let next = forward.popLast() {
                        back.append(selection)
                        selection = next
                        query = ""
                    }
                } label: {
                    Image(systemName: "chevron.right").frame(width: 36, height: 32).contentShape(Rectangle())
                }
                .disabled(forward.isEmpty).help("進む").accessibilityLabel("進む")
                .keyboardShortcut("]", modifiers: .command)
            }
            .buttonStyle(.plain)
            .font(.system(size: 15, weight: .medium))
            .foregroundStyle(.secondary)
            .background(Color(nsColor: .controlBackgroundColor), in: Capsule())
            .overlay(Capsule().strokeBorder(Color.primary.opacity(0.09)))
            Text(selection.title).font(.system(size: 16, weight: .semibold)).accessibilityAddTraits(.isHeader)
            Spacer()
        }
        .padding(.horizontal, 16)
        .frame(height: 52)
    }

    var body: some View {
        HStack(spacing: 0) {
            sidebar
            VStack(spacing: 0) {
                heading
                switch selection {
                case .dictionary: DictionarySettingsView(model: model).padding([.horizontal, .bottom], 20)
                case .history: HistorySettingsView(model: model).padding([.horizontal, .bottom], 20)
                default: GeneralSettingsView(model: model, tab: selection).id(selection)
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
            .background(scheme == .dark ? Color(white: 0.135) : Color(white: 0.975))
        }
        .background {
            Button("設定を検索") { searching = true }
                .keyboardShortcut("f", modifiers: .command)
                .opacity(0).allowsHitTesting(false).accessibilityHidden(true)
        }
        .ignoresSafeArea()
        .frame(minWidth: 760, minHeight: 510)
        .alert(
            "操作を完了できませんでした",
            isPresented: Binding(
                get: { model.errorMessage != nil },
                set: { if !$0 { model.errorMessage = nil } }
            )
        ) {
            Button("OK", role: .cancel) {}
        } message: {
            Text(model.errorMessage ?? "")
        }
    }
}

private struct PreferenceSwitch: View {
    let title: String
    let detail: String
    @Binding var enabled: Bool

    var body: some View {
        HStack(spacing: 16) {
            VStack(alignment: .leading, spacing: 3) {
                Text(title)
                Text(detail).font(.callout).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            }
            Spacer(minLength: 0)
            Toggle(title, isOn: $enabled)
                .labelsHidden()
                .controlSize(.small)
        }
        .padding(.vertical, 3)
    }
}

private struct GeneralSettingsView: View {
    @ObservedObject var model: SettingsModel
    let tab: SettingsTab
    @State private var confirmsUninstall = false

    var body: some View {
        Form {
            if tab == .general {
                Section("変換") {
                    PreferenceSwitch(title: "ライブ変換", detail: "入力中に変換します。Escで今回の入力だけ停止できます。", enabled: $model.liveConversion)
                    PreferenceSwitch(title: "入力ミスの訂正候補", detail: "辞書にないローマ字入力から、正しい読みを推測します。", enabled: $model.typoCorrectionEnabled)
                }
                Section("補完と学習") {
                    PreferenceSwitch(title: "入力中に候補を表示", detail: "履歴や辞書から続きを提案します。Tabで候補を確定できます。", enabled: $model.historyCompletion)
                    PreferenceSwitch(title: "確定した候補を学習", detail: "選んだ変換や補完を、このMacに最大500件保存します。", enabled: $model.historyLearning)
                }
                if SystemInstallation.canUninstall {
                    Section("アプリ") {
                        HStack {
                            VStack(alignment: .leading, spacing: 2) {
                                Text("SlimeをこのMacから削除")
                                Text("ユーザー辞書、設定、入力履歴は残します。")
                                    .font(.caption)
                                    .foregroundStyle(.secondary)
                            }
                            Spacer()
                            Button("アンインストール…", role: .destructive) {
                                confirmsUninstall = true
                            }
                        }
                    }
                }
            } else if tab == .dates {
                Section("日付候補") {
                    ForEach(DateCandidateFormat.allCases) { format in
                        HStack(spacing: 12) {
                            VStack(alignment: .leading, spacing: 2) {
                                Text(format.name)
                                Text(format.example)
                                    .font(.caption)
                                    .foregroundStyle(.secondary)
                            }
                            Spacer()
                            Toggle(format.name, isOn: Binding(
                                get: { model.isDateCandidateFormatEnabled(format) },
                                set: { model.setDateCandidateFormat(format, enabled: $0) }
                            ))
                            .labelsHidden()
                            .controlSize(.small)
                        }
                    }
                    Text("「きのう」「きょう」「あした」の変換候補に、選択した形式だけを表示します。")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
            } else if tab == .packs {
                Section("分野別辞書") {
                    DomainDictionaryToggle(
                        title: "テクノロジー",
                        description: "プログラミング、インフラ、ソフトウェア開発の用語",
                        mask: 1 << 0,
                        model: model
                    )
                    DomainDictionaryToggle(
                        title: "ビジネス",
                        description: "契約、請求、会計、社内手続きの用語",
                        mask: 1 << 1,
                        model: model
                    )
                    DomainDictionaryToggle(
                        title: "クリエイティブ",
                        description: "デザイン、映像、制作進行の用語",
                        mask: 1 << 2,
                        model: model
                    )
                    Text("必要な辞書だけを有効にできます。基本辞書とユーザー辞書は常に利用されます。")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
                Section("追加辞書") {
                    if model.installedDictionaryPacks.isEmpty {
                        Text("インストール済みの追加辞書はありません。")
                            .foregroundStyle(.secondary)
                    } else {
                        ForEach(model.installedDictionaryPacks) { pack in
                            InstalledDictionaryPackRow(pack: pack)
                        }
                    }
                    ForEach(model.dictionaryPackLoadIssues, id: \.file) { issue in
                        Label {
                            Text("\(issue.file): \(issue.message)")
                        } icon: {
                            Image(systemName: "exclamationmark.triangle")
                        }
                        .foregroundStyle(.orange)
                    }
                    HStack {
                        Text("追加辞書パックは、このMacにインストールすると自動的に有効になります。")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                        Spacer()
                        Button("再読み込み") {
                            model.reloadInstalledDictionaryPacks()
                        }
                    }
                }
            }
        }
        .formStyle(.grouped)
        .scrollContentBackground(.hidden)
        .toggleStyle(.switch)
        .confirmationDialog(
            "Slimeをアンインストールしますか？",
            isPresented: $confirmsUninstall
        ) {
            Button("アンインストール", role: .destructive) {
                model.uninstallSystemApp()
            }
            Button("キャンセル", role: .cancel) {}
        } message: {
            Text("管理者の確認後に入力メソッド本体を削除します。ユーザー辞書、設定、入力履歴は残ります。入力メニューへ反映するには、サインアウトが必要な場合があります。")
        }
    }
}

private struct DomainDictionaryToggle: View {
    let title: String
    let description: String
    let mask: UInt32
    @ObservedObject var model: SettingsModel
    @State private var showsWords = false

    var body: some View {
        // A multiline Toggle label makes the Form align the switch with the
        // first text line while the sibling button centers on the whole row;
        // keeping the switch label-free centers both controls together.
        HStack(spacing: 12) {
            VStack(alignment: .leading, spacing: 2) {
                Text(title)
                Text(description)
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
            Spacer()
            Toggle(title, isOn: Binding(
                get: { model.isDictionaryPackEnabled(mask) },
                set: { model.setDictionaryPack(mask, enabled: $0) }
            ))
            .labelsHidden()
            .controlSize(.small)
            Button {
                showsWords = true
            } label: {
                Image(systemName: "list.bullet.rectangle")
            }
            .buttonStyle(.borderless)
            .help("収録語を見る")
        }
        .sheet(isPresented: $showsWords) {
            DomainDictionaryWordsView(title: title, source: .bundled(mask))
        }
    }
}

private struct InstalledDictionaryPackRow: View {
    let pack: InstalledDictionaryPack
    @State private var showsWords = false

    var body: some View {
        HStack(spacing: 12) {
            VStack(alignment: .leading, spacing: 2) {
                Text(pack.name)
                Text(packSummary)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                if pack.candidateMode == "model-rescore-only" {
                    Text("高精度モデルで候補を再評価するときのみ使用")
                        .font(.caption2)
                        .foregroundStyle(.secondary)
                }
                if let provenance = pack.provenance {
                    Text("提供元: \(provenance)")
                        .font(.caption2)
                        .foregroundStyle(.secondary)
                }
            }
            Spacer()
            Button {
                showsWords = true
            } label: {
                Image(systemName: "list.bullet.rectangle")
            }
            .buttonStyle(.borderless)
            .help("収録語を見る")
        }
        .sheet(isPresented: $showsWords) {
            DomainDictionaryWordsView(title: pack.name, source: .installed(pack.id))
        }
    }

    private var packSummary: String {
        var components = ["バージョン \(pack.version)", "\(pack.entryCount)語"]
        if pack.contextRuleCount > 0 {
            components.append("文脈ルール\(pack.contextRuleCount)件")
        }
        return components.joined(separator: "・")
    }
}

private enum DictionaryWordSource {
    case bundled(UInt32)
    case installed(String)

    func load() throws -> [DomainDictionaryWord] {
        switch self {
        case let .bundled(mask):
            try DomainDictionaryCatalog.loader(mask)
        case let .installed(id):
            try InstalledDictionaryPackBridge.wordsLoader(id)
        }
    }

    var explanation: String {
        switch self {
        case .bundled:
            "この辞書はアプリに組み込まれていて、編集はユーザー辞書で行います。"
        case .installed:
            "この追加辞書は別ライセンスでインストールされています。"
        }
    }
}

private struct DomainDictionaryWordsView: View {
    let title: String
    let source: DictionaryWordSource
    @Environment(\.dismiss) private var dismiss
    @State private var words: [DomainDictionaryWord] = []
    @State private var query = ""
    @State private var loadError: String?

    private var filteredWords: [DomainDictionaryWord] {
        let query = query.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !query.isEmpty else { return words }
        return words.filter {
            $0.reading.localizedStandardContains(query)
                || $0.surface.localizedStandardContains(query)
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            VStack(alignment: .leading, spacing: 4) {
                Text("「\(title)」の収録語")
                    .font(.title3.weight(.semibold))
                Text(source.explanation)
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }

            HStack(spacing: 8) {
                Image(systemName: "magnifyingglass")
                    .foregroundStyle(.secondary)
                TextField("読みまたは単語を検索", text: $query)
                    .textFieldStyle(.plain)
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 7)
            .background(.quaternary.opacity(0.7), in: RoundedRectangle(cornerRadius: 7))

            List(filteredWords) { word in
                HStack {
                    Text(word.reading)
                        .frame(width: 180, alignment: .leading)
                        .foregroundStyle(.secondary)
                    Text(word.surface)
                }
            }
            .overlay {
                if filteredWords.isEmpty {
                    EmptyStateView(
                        title: words.isEmpty ? "収録語を読み込めませんでした" : "一致する単語がありません",
                        systemImage: "character.book.closed",
                        description: words.isEmpty
                            ? (loadError ?? "IMEを再起動してからもう一度開いてください。")
                            : "別の読みまたは単語で検索してください。"
                    )
                }
            }

            HStack {
                Text("\(words.count)語")
                    .foregroundStyle(.secondary)
                Spacer()
                Button("閉じる") { dismiss() }
                    .keyboardShortcut(.cancelAction)
            }
        }
        .padding(20)
        .frame(width: 480, height: 440)
        .onAppear {
            do {
                words = try source.load()
            } catch {
                loadError = error.localizedDescription
            }
        }
    }
}

private struct DictionarySettingsView: View {
    @ObservedObject var model: SettingsModel

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            VStack(alignment: .leading, spacing: 4) {
                Text("単語を直接追加するか、ほかの日本語入力から移行できます。")
                    .foregroundStyle(.secondary)
            }

            HStack(spacing: 8) {
                TextField("読み（ひらがな）", text: $model.reading)
                TextField("単語", text: $model.surface)
                Button("追加") { model.addDictionaryEntry() }
                    .keyboardShortcut(.return, modifiers: [])
            }

            HStack(spacing: 8) {
                Image(systemName: "magnifyingglass")
                    .foregroundStyle(.secondary)
                TextField("読みまたは単語を検索", text: $model.dictionaryQuery)
                    .textFieldStyle(.plain)
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 7)
            .background(.quaternary.opacity(0.7), in: RoundedRectangle(cornerRadius: 7))

            List(model.filteredDictionary) { entry in
                HStack {
                    Text(entry.reading)
                        .frame(width: 180, alignment: .leading)
                    Text(entry.surface)
                    Spacer()
                    Button {
                        model.removeDictionaryEntry(entry)
                    } label: {
                        Image(systemName: "trash")
                    }
                    .buttonStyle(.borderless)
                    .help("削除")
                }
            }
            .overlay {
                if model.filteredDictionary.isEmpty {
                    EmptyStateView(
                        title: model.dictionary.isEmpty ? "ユーザー辞書は空です" : "一致する単語がありません",
                        systemImage: "character.book.closed",
                        description: model.dictionary.isEmpty
                            ? "直接追加するか、既存の辞書を読み込めます。"
                            : "別の読みまたは単語で検索してください。"
                    )
                }
            }

            HStack {
                Button("辞書を読み込む…") { model.importDictionary() }
                Button("書き出す…") { model.exportDictionary() }
                    .disabled(model.dictionary.isEmpty)
                Menu("その他") {
                    Button("再読み込み") { model.reloadDictionary() }
                    Button("Finderで表示") { UserDataStore.shared.revealDictionary() }
                }
                Spacer()
                if let notice = model.noticeMessage {
                    Text(notice)
                        .lineLimit(1)
                        .help(notice)
                        .foregroundStyle(.secondary)
                } else {
                    Text("\(model.dictionary.count)件")
                        .foregroundStyle(.secondary)
                }
            }
        }
        .padding(.top, 8)
    }
}

private struct HistorySettingsView: View {
    @ObservedObject var model: SettingsModel
    @State private var confirmsClear = false

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            VStack(alignment: .leading, spacing: 4) {
                Text("補完と変換順位に使われる、このMac内だけの学習データです。")
                    .foregroundStyle(.secondary)
            }

            HStack(spacing: 8) {
                Image(systemName: "magnifyingglass")
                    .foregroundStyle(.secondary)
                TextField("読みまたは確定結果を検索", text: $model.historyQuery)
                    .textFieldStyle(.plain)
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 7)
            .background(.quaternary.opacity(0.7), in: RoundedRectangle(cornerRadius: 7))

            List(model.filteredHistory) { entry in
                HStack {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(entry.surface)
                        Text(entry.reading)
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                    Spacer()
                    Text("\(entry.count)回")
                        .foregroundStyle(.secondary)
                    Text(
                        entry.lastUsed,
                        format: .relative(presentation: .named, unitsStyle: .abbreviated)
                    )
                        .environment(\.locale, Locale(identifier: "ja_JP"))
                        .lineLimit(1)
                        .frame(width: 100, alignment: .trailing)
                        .foregroundStyle(.secondary)
                    Button {
                        model.removeHistoryEntry(entry)
                    } label: {
                        Image(systemName: "trash")
                    }
                    .buttonStyle(.borderless)
                    .help("この履歴を削除")
                }
            }
            .overlay {
                if model.filteredHistory.isEmpty {
                    EmptyStateView(
                        title: model.history.isEmpty ? "入力履歴はありません" : "一致する履歴がありません",
                        systemImage: "clock.arrow.circlepath",
                        description: model.history.isEmpty
                            ? "履歴補完を有効にすると、役立つ確定結果だけが表示されます。"
                            : "別の読みまたは確定結果で検索してください。"
                    )
                }
            }

            HStack {
                Button("再読み込み") { model.reloadHistory() }
                Button("使われない履歴を整理（\(model.lowValueHistoryCount)件）") {
                    model.compactHistory()
                }
                    .disabled(model.lowValueHistoryCount == 0)
                    .help("現在の学習条件では補完に使われない履歴だけを削除")
                Spacer()
                if let notice = model.noticeMessage {
                    Text(notice)
                        .lineLimit(1)
                        .help(notice)
                        .foregroundStyle(.secondary)
                } else {
                    Text("\(model.history.count)件")
                        .foregroundStyle(.secondary)
                }
                Button("すべて消去…", role: .destructive) { confirmsClear = true }
                    .disabled(model.history.isEmpty)
            }
        }
        .padding(.top, 8)
        .confirmationDialog(
            "入力履歴をすべて消去しますか？",
            isPresented: $confirmsClear
        ) {
            Button("すべて消去", role: .destructive) { model.clearHistory() }
            Button("キャンセル", role: .cancel) {}
        } message: {
            Text("この操作は取り消せません。ユーザー辞書は削除されません。")
        }
    }
}

private struct EmptyStateView: View {
    let title: String
    let systemImage: String
    let description: String

    var body: some View {
        VStack(spacing: 8) {
            Image(systemName: systemImage)
                .font(.system(size: 28))
                .foregroundStyle(.secondary)
            Text(title)
                .font(.headline)
            Text(description)
                .font(.caption)
                .foregroundStyle(.secondary)
        }
        .multilineTextAlignment(.center)
    }
}

@MainActor
final class SettingsWindowController: NSWindowController, NSWindowDelegate {
    static let shared = SettingsWindowController()

    private init() {
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 800, height: 550),
                              styleMask: .titled, backing: .buffered, defer: false)
        window.title = "Slime設定"
        window.styleMask = [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView]
        window.titleVisibility = .hidden
        window.titlebarAppearsTransparent = true
        window.isMovableByWindowBackground = true
        window.isReleasedWhenClosed = false
        window.contentMinSize = NSSize(width: 760, height: 510)
        window.setContentSize(NSSize(width: 800, height: 550))
        super.init(window: window)
        window.delegate = self
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("init(coder:) has not been implemented")
    }

    func present(initialTab: SettingsTab = .general) {
        NSApp.setActivationPolicy(.accessory)
        let size = window?.frame.size
        window?.contentViewController = NSHostingController(
            rootView: SettingsRootView(initialTab: initialTab)
        )
        if let size { window?.setContentSize(size) }
        showWindow(nil)
        window?.center()
        window?.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
    }
}

@MainActor
final class SettingsStatusItem: NSObject, NSMenuDelegate {
    static let shared = SettingsStatusItem()

    private let statusItem = NSStatusBar.system.statusItem(withLength: NSStatusItem.squareLength)
    private let liveConversionItem = NSMenuItem(
        title: "ライブ変換",
        action: #selector(toggleLiveConversion(_:)),
        keyEquivalent: ""
    )
    private let historyCompletionItem = NSMenuItem(
        title: "履歴から補完",
        action: #selector(toggleHistoryCompletion(_:)),
        keyEquivalent: ""
    )
    private let historyLearningItem = NSMenuItem(
        title: "入力結果を学習",
        action: #selector(toggleHistoryLearning(_:)),
        keyEquivalent: ""
    )
    private let privateModeItem = NSMenuItem(
        title: "プライベートモード",
        action: #selector(togglePrivateMode(_:)),
        keyEquivalent: ""
    )

    private override init() {
        super.init()
        if let button = statusItem.button {
            button.image = NSImage(systemSymbolName: "gearshape", accessibilityDescription: "Slime設定")
            button.toolTip = "Slime設定"
        }

        let menu = NSMenu(title: "Slime")
        menu.delegate = self
        liveConversionItem.target = self
        historyCompletionItem.target = self
        historyLearningItem.target = self
        privateModeItem.target = self
        menu.addItem(liveConversionItem)
        menu.addItem(historyCompletionItem)
        menu.addItem(historyLearningItem)
        menu.addItem(.separator())
        menu.addItem(privateModeItem)
        menu.addItem(.separator())
        let settingsItem = NSMenuItem(
            title: "Slime設定…",
            action: #selector(openSettings(_:)),
            keyEquivalent: ","
        )
        settingsItem.target = self
        menu.addItem(settingsItem)
        statusItem.menu = menu
    }

    func install() {
        updateStates()
    }

    func menuWillOpen(_ menu: NSMenu) {
        updateStates()
    }

    @objc private func toggleLiveConversion(_ sender: Any?) {
        IMEPreferences.liveConversion.toggle()
        updateStates()
    }

    @objc private func toggleHistoryCompletion(_ sender: Any?) {
        IMEPreferences.historyCompletion.toggle()
        updateStates()
    }

    @objc private func toggleHistoryLearning(_ sender: Any?) {
        IMEPreferences.historyLearning.toggle()
        updateStates()
    }

    @objc private func togglePrivateMode(_ sender: Any?) {
        InputPrivacySession.toggle()
        updateStates()
    }

    @objc private func openSettings(_ sender: Any?) {
        SettingsWindowController.shared.present()
    }

    private func updateStates() {
        liveConversionItem.state = IMEPreferences.liveConversion ? .on : .off
        historyCompletionItem.state = IMEPreferences.historyCompletion ? .on : .off
        historyLearningItem.state = IMEPreferences.historyLearning ? .on : .off
        privateModeItem.state = InputPrivacySession.isPrivate ? .on : .off
    }
}
