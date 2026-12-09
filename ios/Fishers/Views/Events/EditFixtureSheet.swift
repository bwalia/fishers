import SwiftUI

/// Change a fixture's name, time or ground. Only what changed is sent, so a
/// new name on its own does not tell everybody the fixture moved.
struct EditFixtureSheet: View {
    let event: Event
    let onSaved: (Event) -> Void
    @Environment(\.dismiss) private var dismiss

    @State private var title: String
    @State private var start: Date
    @State private var end: Date
    @State private var venueId: UUID?
    /// The hosting club's grounds; nil while they load, and if they could not.
    @State private var venues: [Venue]?
    @State private var loadingVenues = true
    @State private var busy = false
    @State private var error: String?

    init(event: Event, onSaved: @escaping (Event) -> Void) {
        self.event = event
        self.onSaved = onSaved
        _title = State(initialValue: event.title)
        _start = State(initialValue: event.startAt)
        _end = State(initialValue: event.endAt)
        _venueId = State(initialValue: event.venueId)
    }

    private var nameMissing: Bool { title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }
    private var finishesTooSoon: Bool { end <= start }
    private var changes: UpdateEventBody {
        .changes(from: event, title: title, start: start, end: end, venueId: venueId)
    }

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    TextField(t("fe.name"), text: $title)
                } header: {
                    Text(t("fe.name"))
                } footer: {
                    if nameMissing {
                        Text(t("fe.name_needed")).foregroundStyle(FishersTheme.unavailable)
                    }
                }

                Section {
                    DatePicker(t("fe.starts"), selection: $start, displayedComponents: [.date, .hourAndMinute])
                    DatePicker(t("fe.finishes"), selection: $end, displayedComponents: [.date, .hourAndMinute])
                } footer: {
                    if finishesTooSoon {
                        Text(t("fe.finish_after_start")).foregroundStyle(FishersTheme.unavailable)
                    }
                }

                Section {
                    groundRow
                } header: {
                    Text(t("fe.ground"))
                } footer: {
                    Text(t("fe.edit_hint"))
                }

                if let error {
                    Section {
                        Text(error).foregroundStyle(FishersTheme.unavailable)
                    }
                }
            }
            .disabled(busy)
            .navigationTitle(t("fe.edit"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(t("fe.cancel")) { dismiss() }
                        .disabled(busy)
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button(busy ? t("fe.saving") : t("fe.save")) {
                        Task { await save() }
                    }
                    .disabled(busy || nameMissing || finishesTooSoon || changes.isEmpty)
                }
            }
            .interactiveDismissDisabled(busy)
            // A fixture that moves keeps its length, as the server does when
            // only the start is sent. Finishes can still be changed after.
            .onChange(of: start) { before, now in
                end = end.addingTimeInterval(now.timeIntervalSince(before))
            }
            .task {
                venues = try? await FishersAPI.venues(clubId: event.clubId)
                loadingVenues = false
            }
        }
    }

    @ViewBuilder
    private var groundRow: some View {
        if let venues {
            if venues.isEmpty && venueId == nil {
                Text(t("ev.no_grounds_saved_plain"))
                    .font(FishersTheme.footnote)
                    .foregroundStyle(.secondary)
            } else {
                Picker(t("fe.ground"), selection: $venueId) {
                    Text(t("fe.no_ground")).tag(UUID?.none)
                    ForEach(venues) { Text($0.name).tag(Optional($0.id)) }
                }
            }
        } else if loadingVenues {
            ProgressView()
        }
        // Not loaded: no picker, and the ground is left as it is.
    }

    private func save() async {
        let body = changes
        guard !body.isEmpty else {
            dismiss()
            return
        }
        busy = true
        error = nil
        defer { busy = false }
        do {
            let updated = try await FishersAPI.updateEvent(id: event.id, body)
            onSaved(updated)
            dismiss()
        } catch {
            self.error = (error as? APIError)?.friendlyMessage ?? t("fe.could_not_save")
        }
    }
}
