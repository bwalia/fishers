package com.fishers.app.views.fixtures

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Event
import androidx.compose.material.icons.filled.Schedule
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.SheetValue
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp
import com.fishers.app.fixtures.FixtureDraft
import com.fishers.app.fixtures.Venue
import com.fishers.app.fixtures.formatDay
import com.fishers.app.fixtures.formatTime
import com.fishers.app.i18n.t
import com.fishers.app.views.components.ButtonLabel
import com.fishers.app.views.components.ButtonRow
import java.time.LocalDate
import java.time.LocalDateTime

/** Which of the form's four pickers is open. */
private enum class Picking { StartDate, StartTime, EndDate, EndTime }

/**
 * Edit a fixture: its name, when it starts and finishes, and the ground —
 * the same buttons and chips as scheduling one. It cannot be swiped away
 * half-way through a save.
 */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
internal fun EditFixtureSheet(
    draft: FixtureDraft,
    /** The hosting club's grounds. */
    venues: List<Venue>,
    saving: Boolean,
    error: String?,
    onChange: (FixtureDraft) -> Unit,
    onSave: () -> Unit,
    onDismiss: () -> Unit,
) {
    val busy by rememberUpdatedState(saving)
    val sheetState = rememberModalBottomSheetState(
        skipPartiallyExpanded = true,
        confirmValueChange = remember { { value: SheetValue -> value != SheetValue.Hidden || !busy } },
    )
    var picking by rememberSaveable { mutableStateOf<Picking?>(null) }

    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = sheetState) {
        Column(
            Modifier
                .fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .imePadding()
                .padding(start = 16.dp, end = 16.dp, bottom = 24.dp),
            verticalArrangement = Arrangement.spacedBy(20.dp),
        ) {
            Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Text(t("fe.edit"), style = MaterialTheme.typography.titleLarge, modifier = Modifier.semantics { heading() })
                Hint(t("fe.edit_hint"))
            }

            val nameProblem = draft.nameProblem
            OutlinedTextField(
                value = draft.name,
                onValueChange = { onChange(draft.copy(name = it)) },
                label = { Text(t("fe.name")) },
                isError = nameProblem != null,
                supportingText = nameProblem?.let { { Text(it) } },
                enabled = !saving,
                singleLine = true,
                keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences, imeAction = ImeAction.Done),
                modifier = Modifier.fillMaxWidth(),
            )

            Section(t("fe.starts")) {
                DateAndTime(
                    draft.start,
                    enabled = !saving,
                    onDate = { picking = Picking.StartDate },
                    onTime = { picking = Picking.StartTime },
                )
            }

            Section(t("fe.finishes")) {
                DateAndTime(
                    draft.end,
                    enabled = !saving,
                    onDate = { picking = Picking.EndDate },
                    onTime = { picking = Picking.EndTime },
                )
                draft.timeProblem?.let { ErrorText(it) }
            }

            Section(t("fe.ground")) {
                FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    FilterChip(
                        selected = draft.venueId == null,
                        onClick = { onChange(draft.copy(venueId = null)) },
                        label = { Text(t("fe.no_ground")) },
                        enabled = !saving,
                        modifier = Modifier.heightIn(min = 48.dp),
                    )
                    venues.forEach { venue ->
                        FilterChip(
                            selected = venue.id == draft.venueId,
                            onClick = { onChange(draft.copy(venueId = venue.id)) },
                            label = { Text(venue.name) },
                            enabled = !saving,
                            modifier = Modifier.heightIn(min = 48.dp),
                        )
                    }
                }
            }

            error?.let { ErrorText(it) }

            val save = if (saving) t("fe.saving") else t("fe.save")
            ButtonRow(labels = listOf(save, t("fe.cancel"))) { i, m ->
                if (i == 0) {
                    Button(onClick = onSave, enabled = !saving && draft.isValid, modifier = m.heightIn(min = 48.dp)) {
                        ButtonLabel(save)
                    }
                } else {
                    OutlinedButton(onClick = onDismiss, enabled = !saving, modifier = m.heightIn(min = 48.dp)) {
                        ButtonLabel(t("fe.cancel"))
                    }
                }
            }
        }
    }

    // An upcoming fixture is not moved into the past by a slip of the thumb;
    // one already played can still have its date put right.
    val today = remember { LocalDate.now() }
    when (picking) {
        Picking.StartDate -> DayPicker(
            draft.start.toLocalDate(),
            onPick = { onChange(draft.withStartDate(it)); picking = null },
            onDismiss = { picking = null },
            earliest = minOf(today, draft.start.toLocalDate()),
        )
        Picking.StartTime -> TimeOfDayPicker(
            draft.start.toLocalTime(),
            onPick = { onChange(draft.withStartTime(it)); picking = null },
            onDismiss = { picking = null },
        )
        Picking.EndDate -> DayPicker(
            draft.end.toLocalDate(),
            onPick = { onChange(draft.withEndDate(it)); picking = null },
            onDismiss = { picking = null },
            earliest = minOf(draft.start.toLocalDate(), draft.end.toLocalDate()),
        )
        Picking.EndTime -> TimeOfDayPicker(
            draft.end.toLocalTime(),
            onPick = { onChange(draft.withEndTime(it)); picking = null },
            onDismiss = { picking = null },
        )
        null -> Unit
    }
}

/** The day and the time, side by side when they fit — as on the schedule form. */
@Composable
private fun DateAndTime(at: LocalDateTime, enabled: Boolean, onDate: () -> Unit, onTime: () -> Unit) {
    val day = formatDay(at.toLocalDate())
    val time = formatTime(at.toLocalTime())
    ButtonRow(labels = listOf(day, time), extra = 32.dp) { i, m ->
        if (i == 0) {
            OutlinedButton(onClick = onDate, enabled = enabled, modifier = m.heightIn(min = 48.dp)) {
                Icon(Icons.Filled.Event, contentDescription = t("fe.date"))
                ButtonLabel(day, Modifier.padding(start = 8.dp))
            }
        } else {
            OutlinedButton(onClick = onTime, enabled = enabled, modifier = m.heightIn(min = 48.dp)) {
                Icon(Icons.Filled.Schedule, contentDescription = t("fe.time"))
                ButtonLabel(time, Modifier.padding(start = 8.dp))
            }
        }
    }
}
