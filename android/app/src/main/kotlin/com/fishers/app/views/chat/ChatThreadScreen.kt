package com.fishers.app.views.chat

import com.fishers.app.i18n.t
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.Send
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.tooling.preview.Preview
import androidx.compose.ui.unit.dp
import com.fishers.app.R
import com.fishers.app.chat.AgentProposal
import com.fishers.app.chat.ChatMessage
import com.fishers.app.chat.ChatThreadState
import com.fishers.app.net.FishersApi
import retrofit2.Retrofit
import com.fishers.app.safety.ReportSubjectKind
import com.fishers.app.theme.FishersTheme
import com.fishers.app.views.safety.ReportOrBlock

/**
 * One thread — `ChatThreadView.swift`.
 *
 * Three kinds of message, and they do not look alike: what somebody typed,
 * what the app did, and what the agent suggested. A system line that reads like
 * a person is how a captain ends up arguing with a robot.
 */
@Composable
fun ChatThreadScreen(
    title: String,
    state: ChatThreadState,
    onSend: (String) -> Unit,
    api: FishersApi,
    modifier: Modifier = Modifier,
    /// Blocking somebody has to take their messages off this screen now, not
    /// on the next load: the thread is already in state.
    onBlocked: (String) -> Unit = {},
    /// Apply (true) or turn down (false) one of the assistant's suggestions.
    onDecide: (AgentProposal, Boolean) -> Unit = { _, _ -> },
) {
    var draft by rememberSaveable { mutableStateOf("") }
    val listState = rememberLazyListState()

    // Follow the conversation down as it grows, the way a thread should.
    LaunchedEffect(state.messages.size) {
        if (state.messages.isNotEmpty()) listState.animateScrollToItem(state.messages.lastIndex)
    }

    Column(modifier.fillMaxSize().imePadding()) {
        if (state.proposals.isNotEmpty()) {
            Proposals(state.proposals, busy = state.isDeciding, onDecide = onDecide)
        }
        Box(Modifier.weight(1f)) {
            when {
                state.isFirstLoad && state.isLoading ->
                    Box(Modifier.fillMaxSize(), Alignment.Center) { CircularProgressIndicator() }

                state.messages.isEmpty() -> Box(Modifier.fillMaxSize(), Alignment.Center) {
                    Text(
                        state.error ?: t("rest.nothing_said_yet"),
                        style = MaterialTheme.typography.bodyMedium,
                    )
                }

                else -> LazyColumn(
                    state = listState,
                    modifier = Modifier.fillMaxSize(),
                    contentPadding = androidx.compose.foundation.layout.PaddingValues(16.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    items(state.messages, key = { it.id }) {
                        MessageRow(it, api = api, onBlocked = onBlocked)
                    }
                }
            }
        }

        state.error?.takeIf { state.messages.isNotEmpty() }?.let {
            Text(
                it,
                color = MaterialTheme.colorScheme.error,
                style = MaterialTheme.typography.bodySmall,
                modifier = Modifier.padding(horizontal = 16.dp),
            )
        }

        Row(
            Modifier.fillMaxWidth().padding(12.dp),
            verticalAlignment = Alignment.Bottom,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            OutlinedTextField(
                value = draft,
                onValueChange = { draft = it },
                modifier = Modifier.weight(1f),
                placeholder = { Text(t("rest.message_someone", vars = mapOf("name" to title))) },
                maxLines = 4,
            )
            IconButton(
                onClick = { onSend(draft); draft = "" },
                enabled = draft.isNotBlank() && !state.isSending,
            ) {
                Icon(Icons.AutoMirrored.Filled.Send, contentDescription = t("rest.send"))
            }
        }
    }
}

/**
 * The assistant's suggestions, above the thread — `proposalsHeader` in
 * `ChatThreadView.swift`. Capped in height so a few of them never push the
 * conversation off the screen.
 */
@Composable
private fun Proposals(
    proposals: List<AgentProposal>,
    busy: Boolean,
    onDecide: (AgentProposal, Boolean) -> Unit,
) {
    Column(
        Modifier
            .fillMaxWidth()
            .heightIn(max = 280.dp)
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 16.dp, vertical = 8.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Text(
            t("rest.suggestions_from_the_assistant"),
            style = MaterialTheme.typography.labelLarge,
            color = MaterialTheme.colorScheme.onSurface.copy(alpha = 0.7f),
        )
        proposals.forEach { proposal ->
            Surface(
                color = MaterialTheme.colorScheme.secondaryContainer,
                shape = RoundedCornerShape(12.dp),
                modifier = Modifier.fillMaxWidth(),
            ) {
                Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text(
                        t(proposalKindKey(proposal.kind)),
                        style = MaterialTheme.typography.labelMedium,
                        color = MaterialTheme.colorScheme.primary,
                    )
                    if (proposal.rationale.isNotBlank()) {
                        Text(proposal.rationale, style = MaterialTheme.typography.bodyMedium)
                    }
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        Button(onClick = { onDecide(proposal, true) }, enabled = !busy) {
                            Text(t("rest.do_it"))
                        }
                        TextButton(onClick = { onDecide(proposal, false) }, enabled = !busy) {
                            Text(t("rest.no_thanks"))
                        }
                    }
                }
            }
        }
    }
}

/** The server's kinds (`ProposalKind` in backend/domain/src/agent.rs). */
internal fun proposalKindKey(kind: String): String = when (kind) {
    "availability" -> "le.set_availability"
    "squad" -> "le.change_the_squad"
    "payment_chase" -> "le.chase_a_fee"
    else -> "le.post_to_the_thread"
}

@Composable
private fun MessageRow(
    message: ChatMessage,
    api: FishersApi,
    onBlocked: (String) -> Unit,
) {
    when {
        // Not a person talking, and it must not look like one.
        message.isSystem -> Text(
            message.body,
            style = MaterialTheme.typography.bodySmall,
            fontStyle = FontStyle.Italic,
            color = MaterialTheme.colorScheme.onSurface.copy(alpha = 0.7f),
            modifier = Modifier.fillMaxWidth(),
        )

        else -> Surface(
            color = if (message.isAgent) MaterialTheme.colorScheme.secondaryContainer
            else MaterialTheme.colorScheme.surfaceVariant,
            shape = RoundedCornerShape(12.dp),
            modifier = Modifier.widthIn(max = 560.dp),
        ) {
            Column(Modifier.padding(12.dp)) {
                Text(
                    message.senderName ?: if (message.isAgent) stringResource(R.string.brand_name) else "Someone",
                    style = MaterialTheme.typography.labelMedium,
                    color = MaterialTheme.colorScheme.primary,
                )
                Text(message.body, style = MaterialTheme.typography.bodyMedium)
                // Only under something a person wrote. The app's own notes
                // have nobody behind them to report or to block.
                if (!message.isAgent) {
                    ReportOrBlock(
                        api = api,
                        kind = ReportSubjectKind.MESSAGE,
                        subjectId = message.id,
                        personId = message.senderId,
                        personName = message.senderName,
                        onBlocked = onBlocked,
                    )
                }
            }
        }
    }
}

@Preview(showBackground = true)
@Composable
private fun ThreadPreview() {
    FishersTheme {
        ChatThreadScreen(
            // A preview has no network. Retrofit builds the interface lazily,
            // so nothing is validated or called until a request is made —
            // and the preview never makes one.
            api = Retrofit.Builder()
                .baseUrl("http://localhost/")
                .build()
                .create(FishersApi::class.java),
            title = "Lords CC",
            state = ChatThreadState(
                isFirstLoad = false,
                messages = listOf(
                    ChatMessage("1", "c", "u1", "Ravi Patel", "text", "Nets Thursday?", "t"),
                    ChatMessage("2", "c", null, null, "system", "Fixture moved to Saturday", "t"),
                    ChatMessage("3", "c", null, null, "agent", "Nine have said yes.", "t"),
                ),
            ),
            onSend = {},
        )
    }
}
