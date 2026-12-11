package nl.luukblankenstijn.memo

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.size
import androidx.compose.ui.draw.clip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.LocalContentColor
import androidx.compose.foundation.text.InlineTextContent
import androidx.compose.foundation.text.appendInlineContent
import androidx.compose.ui.graphics.takeOrElse
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.LinkAnnotation
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLinkStyles
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.withLink
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import memo.core.Block
import memo.core.Inline
import memo.core.Kind
import memo.core.Request
import memo.core.Response
import memo.tokens.Tokens

@Composable
fun NoteScreen(model: MemoViewModel, screen: Screen.Note) {
    var id by remember { mutableStateOf(screen.id) }
    val noteId = id
    val detail = rememberResponse<Response.Note>(model, noteId?.let { Request.Note(screen.workspace, it) })?.v1
    var editing by remember { mutableStateOf(screen.id == null) }
    var body by remember { mutableStateOf(screen.draft) }
    var base by remember { mutableStateOf<String?>(null) }
    var deleting by remember { mutableStateOf(false) }
    var moving by remember { mutableStateOf(false) }
    val scheme = MaterialTheme.colorScheme

    fun save() {
        val text = body
        if (noteId == null) {
            model.send(Request.AddNote(screen.workspace, text, null)) { response ->
                id = (response as? Response.Note)?.v1?.row?.id
                editing = false
            }
        } else {
            model.send(Request.EditNote(screen.workspace, noteId, text, base)) { editing = false }
        }
    }

    Scaffold(containerColor = scheme.surface) { padding ->
        Column(
            Modifier.padding(padding).fillMaxSize().imePadding().padding(horizontal = Tokens.Size.Space.md.dp),
            verticalArrangement = Arrangement.spacedBy(Tokens.Size.Space.md.dp),
        ) {
            Header(if (editing && noteId == null) "New note" else "", model::back) {
                if (editing) {
                    MemoIconButton(Tokens.Icon.Ui.close, "Cancel") {
                        if (noteId == null) model.back() else editing = false
                    }
                    MemoIconButton(Tokens.Icon.Action.complete, "Save", scheme.primary, enabled = body.isNotBlank(), onClick = ::save)
                } else if (detail != null) {
                    MemoIconButton(Tokens.Icon.Action.edit, "Edit") {
                        body = detail.body
                        base = detail.body
                        editing = true
                    }
                    MemoIconButton(Tokens.Icon.Action.moveWorkspace, "Move to workspace") { moving = true }
                    MemoIconButton(Tokens.Icon.Action.delete, "Delete", scheme.error) { deleting = true }
                }
            }
            if (editing) {
                Panel(Modifier.fillMaxWidth().weight(1f).padding(bottom = Tokens.Size.Space.md.dp)) {
                    Box(Modifier.fillMaxSize().padding(Tokens.Size.Space.lg.dp)) {
                        if (body.isEmpty()) {
                            Text("# Title\n\nWrite in Markdown", color = scheme.onSurfaceVariant, style = MaterialTheme.typography.bodyLarge)
                        }
                        BasicTextField(
                            value = body,
                            onValueChange = { body = it },
                            textStyle = MaterialTheme.typography.bodyLarge.copy(color = scheme.onSurface),
                            cursorBrush = SolidColor(scheme.primary),
                            keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences),
                            modifier = Modifier.fillMaxSize(),
                        )
                    }
                }
            } else if (detail != null) {
                Column(
                    Modifier.verticalScroll(rememberScrollState()).padding(bottom = Tokens.Size.Space.lg.dp),
                    verticalArrangement = Arrangement.spacedBy(Tokens.Size.Space.sm.dp),
                ) {
                    Row(horizontalArrangement = Arrangement.spacedBy(Tokens.Size.Space.sm.dp), modifier = Modifier.padding(horizontal = Tokens.Size.Space.xs.dp)) {
                        StatusPill(screen.workspace, Tokens.Color.Text.secondary.color())
                        detail.row.checklist?.let { StatusPill("${it.done}/${it.total} done", Tokens.Color.Text.highlight.color()) }
                        detail.row.updated?.let { StatusPill("Updated ${it.label}", Tokens.Color.Text.secondary.color()) }
                    }
                    Panel(Modifier.fillMaxWidth()) {
                        Column(
                            Modifier.padding(Tokens.Size.Space.lg.dp),
                            verticalArrangement = Arrangement.spacedBy(Tokens.Size.Space.md.dp),
                        ) {
                            Blocks(detail.blocks) { index, checked ->
                                model.send(Request.SetCheck(screen.workspace, Kind.NOTE, detail.row.id, index, checked))
                            }
                        }
                    }
                }
            }
        }
    }

    if (deleting && noteId != null) {
        ConfirmDialog("Delete note?", detail?.row?.title.orEmpty(), "Delete", { deleting = false }) {
            deleting = false
            model.send(Request.Delete(screen.workspace, Kind.NOTE, noteId)) { model.back() }
        }
    }
    if (moving && noteId != null) {
        MoveDialog(model, screen.workspace, { moving = false }) { to ->
            moving = false
            model.send(Request.MoveToWorkspace(screen.workspace, Kind.NOTE, noteId, to)) { model.back() }
        }
    }
}

@Composable
fun Blocks(blocks: List<Block>, onCheck: (UInt, Boolean) -> Unit) {
    blocks.forEach { block -> BlockView(block, onCheck) }
}

@Composable
fun BlockView(block: Block, onCheck: (UInt, Boolean) -> Unit) {
    val typography = MaterialTheme.typography
    when (block) {
        is Block.Heading -> RichText(
            block.content,
            when (block.level.toInt()) {
                1 -> typography.headlineSmall
                2 -> typography.titleLarge
                else -> typography.titleMedium
            },
        )
        is Block.Paragraph -> RichText(block.content, typography.bodyLarge)
        is Block.ListBlock -> Column(verticalArrangement = Arrangement.spacedBy(Tokens.Size.Space.xs.dp)) {
            block.items.forEachIndexed { index, item ->
                Row(verticalAlignment = Alignment.Top, horizontalArrangement = Arrangement.spacedBy(Tokens.Size.Space.xs.dp)) {
                    val check = item.check
                    if (check != null) {
                        Box(
                            Modifier.size(28.dp).clip(RoundedCornerShape(8.dp)).clickable { onCheck(check.index, !check.checked) },
                            contentAlignment = Alignment.Center,
                        ) {
                            AnimatedCheck(
                                check.checked,
                                if (check.checked) Tokens.Color.Text.highlight.color() else MaterialTheme.colorScheme.onSurfaceVariant,
                                20.dp,
                                if (check.checked) "Untick" else "Tick",
                            )
                        }
                    } else {
                        val marker = if (block.ordered) "${(block.start ?: 1uL) + index.toULong()}." else "•"
                        Text(marker, style = typography.bodyLarge, modifier = Modifier.width(28.dp))
                    }
                    Column(
                        Modifier.weight(1f).padding(top = if (check != null) 2.dp else 0.dp),
                        verticalArrangement = Arrangement.spacedBy(Tokens.Size.Space.xs.dp),
                    ) { Blocks(item.blocks, onCheck) }
                }
            }
        }
        is Block.Code -> Box(
            Modifier.fillMaxWidth()
                .background(MaterialTheme.colorScheme.surfaceContainerHigh, RoundedCornerShape(Tokens.Size.Radius.lg.dp))
                .padding(Tokens.Size.Space.md.dp),
        ) { Text(block.text.trimEnd(), style = typography.bodyMedium.copy(fontFamily = FontFamily.Monospace)) }
        is Block.Quote -> Row(Modifier.height(IntrinsicSize.Min)) {
            Box(Modifier.width(3.dp).fillMaxHeight().background(MaterialTheme.colorScheme.primary.copy(alpha = 0.5f), RoundedCornerShape(2.dp)))
            Column(Modifier.padding(start = Tokens.Size.Space.md.dp)) { Blocks(block.blocks, onCheck) }
        }
        Block.Rule -> HorizontalDivider()
        is Block.Math -> FormulaBlock(block.text)
    }
}

@Composable
fun RichText(content: List<Inline>, style: TextStyle) {
    val density = LocalDensity.current
    val color = style.color.takeOrElse { LocalContentColor.current }
    val link = TextLinkStyles(SpanStyle(color = MaterialTheme.colorScheme.primary, textDecoration = TextDecoration.Underline))
    val code = SpanStyle(fontFamily = FontFamily.Monospace, background = MaterialTheme.colorScheme.surfaceContainer)
    val broken = code.copy(color = MaterialTheme.colorScheme.error)
    val formulas = mutableMapOf<String, InlineTextContent>()
    fun AnnotatedString.Builder.add(items: List<Inline>) {
        items.forEach { inline ->
            when (inline) {
                is Inline.Text -> append(inline.text)
                is Inline.Emphasis -> withStyle(SpanStyle(fontStyle = FontStyle.Italic)) { add(inline.content) }
                is Inline.Strong -> withStyle(SpanStyle(fontWeight = FontWeight.Bold)) { add(inline.content) }
                is Inline.Strikethrough -> withStyle(SpanStyle(textDecoration = TextDecoration.LineThrough)) { add(inline.content) }
                is Inline.Code -> withStyle(code) { append(inline.text) }
                is Inline.Link -> withLink(LinkAnnotation.Url(inline.url, link)) { add(inline.content) }
                Inline.Break -> append("\n")
                is Inline.Math -> {
                    val formula = typeset(inline.text, style.fontSize * 1.21f, density, color)
                    if (formula == null) {
                        withStyle(broken) { append("$${inline.text}$") }
                    } else {
                        val id = "math-${formulas.size}"
                        formulas[id] = inlineFormula(formula, density)
                        appendInlineContent(id, "$${inline.text}$")
                    }
                }
            }
        }
    }
    Text(buildAnnotatedString { add(content) }, style = style, inlineContent = formulas)
}
