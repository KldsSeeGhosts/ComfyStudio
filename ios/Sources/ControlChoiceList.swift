import SwiftUI

// MARK: - Choice names (design spec 6.5)

/// Server files arrive as "folder/name" or "folder\name". Outside a folder section the row
/// shows the base name; only rows inside a folder section drop the folder.
enum ChoiceNames {
    private static let separators = CharacterSet(charactersIn: "/\\")

    static func base(_ name: String) -> String {
        name.components(separatedBy: separators).last ?? name
    }

    static func folder(_ name: String) -> String? {
        let parts = name.components(separatedBy: separators)
        guard parts.count > 1 else { return nil }
        return parts.dropLast().joined(separator: "/")
    }
}

extension Control {
    var choiceNames: [String] {
        (choices ?? []).compactMap(\.stringValue)
    }

    /// More than 10 options opens the searchable list instead of a menu (spec 6.5).
    var needsChoiceList: Bool {
        choiceNames.count > 10
    }
}

// MARK: - Choice row (design spec 6.5)

struct ChoiceRow: View {
    @Bindable var model: StudioModel
    let control: Control
    var label: String? = nil

    var body: some View {
        ChoiceTrigger(model: model, control: control) {
            HStack {
                VStack(alignment: .leading, spacing: 2) {
                    Text(label ?? control.label)
                        .font(.studio(.footnote))
                        .foregroundStyle(Palette.text3)
                    Text(displayValue)
                        .font(.studio(.body))
                        .foregroundStyle(Palette.text1)
                        .lineLimit(1)
                        .truncationMode(.middle)
                }
                Spacer(minLength: 8)
                if !control.choiceNames.isEmpty {
                    Image(systemName: control.needsChoiceList ? "chevron.right" : "chevron.up.chevron.down")
                        .font(.studio(.caption2))
                        .foregroundStyle(Palette.text3)
                }
            }
            .frame(minHeight: 52)
            .contentShape(.rect)
        }
    }

    private var displayValue: String {
        control.value.stringValue.map(ChoiceNames.base) ?? "Not set"
    }
}

/// A choice row's tappable presentation: a menu for short lists, a button that presents the
/// searchable list for long ones. Selection gives a haptic and writes the value.
struct ChoiceTrigger<Label: View>: View {
    @Bindable var model: StudioModel
    let control: Control
    @ViewBuilder var label: Label
    @State private var showingList = false
    @State private var selections = 0

    var body: some View {
        Group {
            if control.needsChoiceList {
                Button {
                    showingList = true
                } label: {
                    label
                }
                .buttonStyle(.plain)
                .sheet(isPresented: $showingList) {
                    ChoiceListSheet(control: control) { name in
                        choose(name)
                    }
                }
            } else if control.choiceNames.isEmpty {
                label
            } else {
                Menu {
                    Picker("", selection: selection) {
                        ForEach(control.choiceNames, id: \.self) { choice in
                            Text(choice).tag(choice)
                        }
                    }
                } label: {
                    label
                }
            }
        }
        .sensoryFeedback(.selection, trigger: selections)
    }

    private var selection: Binding<String> {
        Binding(
            get: { control.value.stringValue ?? "" },
            set: { choose($0) }
        )
    }

    private func choose(_ name: String) {
        model.setValue(control: control, value: .string(name))
        selections += 1
    }
}

// MARK: - Searchable choice list (design spec 6.5)

/// Long lists (more than 10 options) search and group by folder. Presented as a sheet because
/// the controls area is not always inside a navigation destination.
struct ChoiceListSheet: View {
    let control: Control
    let select: (String) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var search = ""

    private var current: String { control.value.stringValue ?? "" }

    private var filtered: [String] {
        let text = search.trimmingCharacters(in: .whitespaces)
        guard !text.isEmpty else { return control.choiceNames }
        return control.choiceNames.filter { $0.localizedCaseInsensitiveContains(text) }
    }

    private var sections: [(folder: String, names: [String])] {
        let names = filtered
        guard names.contains(where: { ChoiceNames.folder($0) != nil }) else {
            return [("", names)]
        }
        var groups: [String: [String]] = [:]
        for name in names {
            groups[ChoiceNames.folder(name) ?? "", default: []].append(name)
        }
        let folders = groups.keys.sorted { a, b in
            if a.isEmpty != b.isEmpty { return a.isEmpty }
            return a.localizedStandardCompare(b) == .orderedAscending
        }
        return folders.map { ($0, groups[$0] ?? []) }
    }

    var body: some View {
        NavigationStack {
            List {
                ForEach(sections, id: \.folder) { section in
                    if section.folder.isEmpty {
                        Section {
                            rows(section.names)
                        }
                    } else {
                        Section {
                            rows(section.names)
                        } header: {
                            Text(section.folder)
                                .foregroundStyle(Palette.text2)
                                .textCase(nil)
                        }
                    }
                }
            }
            .navigationTitle(control.label)
            .navigationBarTitleDisplayMode(.inline)
            .searchable(text: $search, prompt: "Search")
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Button("Close") { dismiss() }
                }
            }
        }
        .studioRoot()
        .presentationBackground(Palette.ground)
        .presentationDetents([.large])
    }

    @ViewBuilder
    private func rows(_ names: [String]) -> some View {
        ForEach(names, id: \.self) { name in
            Button {
                select(name)
                dismiss()
            } label: {
                HStack(spacing: 8) {
                    Text(ChoiceNames.base(name))
                        .font(.studio(.body))
                        .foregroundStyle(Palette.text1)
                        .lineLimit(1)
                        .truncationMode(.middle)
                    Spacer(minLength: 8)
                    if name == current {
                        Image(systemName: "checkmark")
                            .font(.studio(.body, strong: true))
                            .foregroundStyle(Palette.text1)
                    }
                }
                .contentShape(.rect)
            }
            .listRowBackground(Palette.raised)
        }
    }
}
