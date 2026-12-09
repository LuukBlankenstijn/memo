package nl.luukblankenstijn.memo

import androidx.activity.compose.LocalActivity
import android.security.KeyChain
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import memo.tokens.Tokens

@Composable
fun SyncSettingsSection() {
    val context = LocalContext.current
    val activity = LocalActivity.current ?: return
    val sync = context.sync
    var registry by remember { mutableStateOf(sync.registry) }
    var discovery by remember { mutableStateOf(sync.discovery) }
    var relay by remember { mutableStateOf(sync.relay) }
    var password by remember { mutableStateOf("") }
    val edited = registry != sync.registry || discovery != sync.discovery || relay != sync.relay
    val field = RoundedCornerShape(14.dp)

    Column(verticalArrangement = Arrangement.spacedBy(Tokens.Size.Space.sm.dp)) {
        Text("Sync", style = MaterialTheme.typography.titleMedium)
        sync.status?.let { Text(it, style = MaterialTheme.typography.bodySmall, color = Tokens.Color.Text.secondary.color()) }
        OutlinedTextField(registry, { registry = it }, label = { Text("Registry address") }, singleLine = true, shape = field, modifier = Modifier.fillMaxWidth())
        OutlinedTextField(discovery, { discovery = it }, label = { Text("Discovery server") }, singleLine = true, shape = field, modifier = Modifier.fillMaxWidth())
        OutlinedTextField(relay, { relay = it }, label = { Text("Relay") }, singleLine = true, shape = field, modifier = Modifier.fillMaxWidth())
        if (edited) {
            Button(onClick = { sync.update(registry, discovery, relay) }) { Text("Save") }
        }
        Row(horizontalArrangement = Arrangement.spacedBy(Tokens.Size.Space.sm.dp)) {
            Pill(sync.certificate != null, {
                KeyChain.choosePrivateKeyAlias(activity, { alias -> alias?.let(sync::selectCertificate) }, null, null, null, sync.certificate)
            }) {
                PillText(sync.certificate?.let { "Certificate: $it" } ?: "Choose certificate", sync.certificate != null)
            }
        }
        OutlinedTextField(
            password,
            { password = it },
            label = { Text(if (sync.hasPassword) "Folder password (set)" else "Folder password") },
            singleLine = true,
            shape = field,
            visualTransformation = PasswordVisualTransformation(),
            modifier = Modifier.fillMaxWidth(),
        )
        if (password.isNotEmpty()) {
            Button(onClick = {
                sync.setPassword(password)
                password = ""
            }) { Text("Save password") }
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
