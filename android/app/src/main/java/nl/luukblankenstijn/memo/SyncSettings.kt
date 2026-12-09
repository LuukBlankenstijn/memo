package nl.luukblankenstijn.memo

import android.security.KeyChain
import androidx.activity.compose.LocalActivity
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import memo.tokens.Tokens

@Composable
fun SyncSettingsSection() {
    val sync = LocalContext.current.sync
    val activity = LocalActivity.current ?: return
    var registry by remember { mutableStateOf(sync.registry) }
    var discovery by remember { mutableStateOf(sync.discovery) }
    var relay by remember { mutableStateOf(sync.relay) }
    var domain by remember { mutableStateOf("") }
    var advanced by remember { mutableStateOf(false) }
    val edited = registry != sync.registry || discovery != sync.discovery || relay != sync.relay
    val field = RoundedCornerShape(14.dp)

    fun fill() {
        val servers = Servers.of(domain)
        registry = servers.registry
        discovery = servers.discovery
        relay = servers.relay
    }

    @Composable
    fun Address(label: String, value: String, onChange: (String) -> Unit) {
        OutlinedTextField(
            value,
            onChange,
            label = { Text(label) },
            singleLine = true,
            shape = field,
            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri),
            trailingIcon = {
                if (value.isNotEmpty()) MemoIconButton(Tokens.Icon.Ui.close, "Clear $label") { onChange("") }
            },
            modifier = Modifier.fillMaxWidth(),
        )
    }

    Column(verticalArrangement = Arrangement.spacedBy(Tokens.Size.Space.sm.dp)) {
        Text("Sync", style = MaterialTheme.typography.titleMedium)
        sync.status?.let { Text(it, style = MaterialTheme.typography.bodySmall, color = Tokens.Color.Text.secondary.color()) }
        Row(horizontalArrangement = Arrangement.spacedBy(Tokens.Size.Space.sm.dp)) {
            Pill(sync.certificate != null, {
                KeyChain.choosePrivateKeyAlias(activity, { alias -> alias?.let(sync::selectCertificate) }, null, null, null, sync.certificate)
            }) {
                PillText(sync.certificate?.let { "Certificate: $it" } ?: "Choose certificate", sync.certificate != null)
            }
        }
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(
                registry.removePrefix("https://").ifEmpty { "No server set" },
                style = MaterialTheme.typography.bodySmall,
                color = Tokens.Color.Text.secondary.color(),
                modifier = Modifier.weight(1f),
            )
            TextButton(onClick = { advanced = !advanced }) { Text(if (advanced) "Done" else "Change server") }
        }
        AnimatedVisibility(advanced) {
            Column(verticalArrangement = Arrangement.spacedBy(Tokens.Size.Space.sm.dp)) {
                OutlinedTextField(
                    domain,
                    { domain = it },
                    label = { Text("Domain") },
                    placeholder = { Text("example.org") },
                    singleLine = true,
                    shape = field,
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri, imeAction = ImeAction.Done),
                    keyboardActions = KeyboardActions(onDone = { fill() }),
                    trailingIcon = {
                        if (domain.isNotBlank()) TextButton(onClick = ::fill) { Text("Fill in") }
                    },
                    modifier = Modifier.fillMaxWidth(),
                )
                Address("Registry", registry) { registry = it }
                Address("Discovery server", discovery) { discovery = it }
                Address("Relay", relay) { relay = it }
            }
        }
        if (edited) {
            Button(onClick = { sync.update(registry, discovery, relay) }, enabled = registry.isNotBlank()) { Text("Save") }
        }
        Text("In the background", style = MaterialTheme.typography.labelLarge, color = Tokens.Color.Text.secondary.color())
        Row(horizontalArrangement = Arrangement.spacedBy(Tokens.Size.Space.sm.dp)) {
            Background.entries.forEach { choice ->
                val selected = sync.background == choice
                Pill(selected, { sync.selectBackground(choice) }) { PillText(choice.label, selected) }
            }
        }
    }
}
