package nl.luukblankenstijn.memo

import androidx.compose.animation.Crossfade
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import memo.core.Request
import memo.core.Response
import memo.core.Segment
import memo.tokens.MemoIcons
import memo.tokens.Tokens

private val icons = mutableMapOf<String, ImageVector>()

fun icon(name: String): ImageVector = icons.getOrPut(name) {
    val builder = ImageVector.Builder(name, 24.dp, 24.dp, 24f, 24f)
    MemoIcons.paths.getValue(name).forEach { path ->
        builder.addPath(
            pathData = PathParser().parsePathString(path).toNodes(),
            stroke = SolidColor(Color.Black),
            strokeLineWidth = 2f,
            strokeLineCap = StrokeCap.Round,
            strokeLineJoin = StrokeJoin.Round,
        )
    }
    builder.build()
}

@Composable
fun MemoIcon(
    name: String,
    description: String?,
    tint: Color = MaterialTheme.colorScheme.onSurfaceVariant,
    size: Dp = Tokens.Size.Icon.md.dp,
) {
    Icon(icon(name), contentDescription = description, tint = tint, modifier = Modifier.size(size))
}

@Composable
fun MemoIconButton(
    name: String,
    description: String,
    tint: Color = MaterialTheme.colorScheme.onSurfaceVariant,
    enabled: Boolean = true,
    onClick: () -> Unit,
) {
    IconButton(onClick = onClick, enabled = enabled) {
        MemoIcon(name, description, if (enabled) tint else tint.copy(alpha = 0.38f), Tokens.Size.Icon.lg.dp)
    }
}

val panelShape = RoundedCornerShape(20.dp)

@Composable
fun Panel(modifier: Modifier = Modifier, content: @Composable ColumnScope.() -> Unit) {
    Surface(modifier, shape = panelShape, color = MaterialTheme.colorScheme.surfaceContainer) {
        Column(content = content)
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
fun Pill(
    selected: Boolean,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    onLongClick: (() -> Unit)? = null,
    content: @Composable RowScope.() -> Unit,
) {
    val scheme = MaterialTheme.colorScheme
    val background by animateColorAsState(if (selected) scheme.secondaryContainer else scheme.surfaceContainer, label = "pill")
    Row(
        modifier.height(36.dp).clip(RoundedCornerShape(18.dp))
            .background(background)
            .combinedClickable(onClick = onClick, onLongClick = onLongClick)
            .padding(horizontal = 14.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        content = content,
    )
}

@Composable
fun PillText(text: String, selected: Boolean) {
    val scheme = MaterialTheme.colorScheme
    val color by animateColorAsState(if (selected) scheme.onSecondaryContainer else scheme.onSurfaceVariant, label = "pill-text")
    Text(
        text,
        color = color,
        style = MaterialTheme.typography.labelLarge,
        maxLines = 1,
    )
}

@Composable
fun StatusPill(text: String, color: Color) {
    Text(
        text,
        color = color,
        fontSize = Tokens.Size.Font.caption.sp,
        fontWeight = FontWeight.Medium,
        maxLines = 1,
        modifier = Modifier.clip(RoundedCornerShape(Tokens.Size.Radius.md.dp))
            .background(color.copy(alpha = 0.14f))
            .padding(horizontal = Tokens.Size.Space.sm.dp, vertical = 2.dp),
    )
}

@Composable
fun PriorityChip(color: Color, size: Dp = 10.dp) {
    val animated by animateColorAsState(color, label = "priority")
    Box(Modifier.size(size).background(animated, RoundedCornerShape(3.dp)))
}

@Composable
fun AnimatedCheck(checked: Boolean, tint: Color, size: Dp, description: String) {
    val scale = remember { Animatable(1f) }
    var first by remember { mutableStateOf(true) }
    LaunchedEffect(checked) {
        if (first) {
            first = false
        } else {
            scale.animateTo(0.7f, tween(90))
            scale.animateTo(1f, spring(dampingRatio = Spring.DampingRatioMediumBouncy, stiffness = Spring.StiffnessMedium))
        }
    }
    val color by animateColorAsState(tint, label = "check")
    Crossfade(checked, label = "check") { done ->
        Box(Modifier.graphicsLayer { scaleX = scale.value; scaleY = scale.value }) {
            MemoIcon(if (done) Tokens.Icon.Item.done else Tokens.Icon.Kind.todo, description, color, size)
        }
    }
}

@Composable
fun StrikeText(
    text: String,
    struck: Boolean,
    color: Color,
    style: TextStyle,
    modifier: Modifier = Modifier,
    maxLines: Int = Int.MAX_VALUE,
) {
    val progress by animateFloatAsState(if (struck) 1f else 0f, tween(320, easing = FastOutSlowInEasing), label = "strike")
    val animatedColor by animateColorAsState(color, tween(320), label = "strike-color")
    var layout by remember { mutableStateOf<TextLayoutResult?>(null) }
    Text(
        text,
        style = style,
        color = animatedColor,
        maxLines = maxLines,
        overflow = TextOverflow.Ellipsis,
        onTextLayout = { layout = it },
        modifier = modifier.drawWithContent {
            drawContent()
            val result = layout ?: return@drawWithContent
            if (progress == 0f) return@drawWithContent
            val lines = (0 until result.lineCount).map { result.getLineLeft(it) to result.getLineRight(it) }
            val total = lines.sumOf { (left, right) -> (right - left).toDouble() }.toFloat()
            var remaining = total * progress
            lines.forEachIndexed { line, (left, right) ->
                if (remaining <= 0f) return@forEachIndexed
                val length = minOf(right - left, remaining)
                val y = (result.getLineTop(line) + result.getLineBottom(line)) / 2
                drawLine(animatedColor, Offset(left, y), Offset(left + length, y), strokeWidth = 1.5.dp.toPx(), cap = StrokeCap.Round)
                remaining -= length
            }
        },
    )
}

@Composable
fun Header(title: String, onBack: (() -> Unit)?, actions: @Composable RowScope.() -> Unit = {}) {
    Row(
        Modifier.fillMaxWidth().height(56.dp).padding(horizontal = Tokens.Size.Space.xs.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (onBack != null) {
            MemoIconButton(Tokens.Icon.Ui.back, "Back", MaterialTheme.colorScheme.onSurface, onClick = onBack)
        }
        Text(
            title,
            style = MaterialTheme.typography.titleLarge,
            fontWeight = FontWeight.SemiBold,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f).padding(start = if (onBack == null) Tokens.Size.Space.md.dp else 0.dp),
        )
        actions()
    }
}

@Composable
fun Divider() {
    Box(
        Modifier.fillMaxWidth().padding(start = 52.dp, end = 16.dp).height(1.dp)
            .background(MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.5f)),
    )
}

@Composable
inline fun <reified T : Response> rememberResponse(model: MemoViewModel, request: Request?): T? {
    val version by model.version.collectAsState()
    var value by remember(request) { mutableStateOf<T?>(null) }
    LaunchedEffect(request, version) {
        value = request?.let { model.query(it) as? T }
    }
    return value
}

@Composable
fun Empty(text: String, modifier: Modifier = Modifier, action: (@Composable () -> Unit)? = null) {
    Column(
        modifier.fillMaxWidth().padding(vertical = 48.dp, horizontal = Tokens.Size.Space.xl.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(Tokens.Size.Space.lg.dp),
    ) {
        Text(text, color = Tokens.Color.Text.secondary.color(), style = MaterialTheme.typography.bodyLarge)
        action?.invoke()
    }
}

@Composable
fun highlighted(segments: List<Segment>): AnnotatedString {
    val highlight = Tokens.Color.Text.highlight.color()
    return buildAnnotatedString {
        segments.forEach { segment ->
            if (segment.highlight) {
                withStyle(SpanStyle(color = highlight, fontWeight = FontWeight.Bold)) { append(segment.text) }
            } else {
                append(segment.text)
            }
        }
    }
}

@Composable
fun TextDialog(
    title: String,
    confirm: String,
    initial: String = "",
    onDismiss: () -> Unit,
    onConfirm: (String) -> Unit,
) {
    var field by remember { mutableStateOf(TextFieldValue(initial, TextRange(0, initial.length))) }
    val focus = remember { FocusRequester() }
    LaunchedEffect(Unit) { focus.requestFocus() }
    val text = field.text
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(title) },
        text = {
            OutlinedTextField(
                value = field,
                onValueChange = { field = it },
                singleLine = true,
                shape = RoundedCornerShape(14.dp),
                modifier = Modifier.focusRequester(focus),
            )
        },
        confirmButton = {
            TextButton(onClick = { onConfirm(text.trim()) }, enabled = text.isNotBlank()) { Text(confirm) }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Cancel") } },
    )
}

@Composable
fun ConfirmDialog(title: String, text: String, confirm: String, onDismiss: () -> Unit, onConfirm: () -> Unit) {
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(title) },
        text = { Text(text) },
        confirmButton = {
            TextButton(onClick = onConfirm) { Text(confirm, color = MaterialTheme.colorScheme.error) }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Cancel") } },
    )
}

@Composable
fun MoveDialog(model: MemoViewModel, from: String, onDismiss: () -> Unit, onMove: (String) -> Unit) {
    val workspaces = rememberResponse<Response.Workspaces>(model, Request.Workspaces)?.v1?.workspaces.orEmpty()
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("Move to workspace") },
        text = {
            Column {
                workspaces.filter { it.name != from }.forEach { workspace ->
                    Row(
                        Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp)).clickable { onMove(workspace.name) }
                            .padding(vertical = Tokens.Size.Space.md.dp, horizontal = Tokens.Size.Space.sm.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(Tokens.Size.Space.md.dp),
                    ) {
                        MemoIcon(Tokens.Icon.Item.workspace, null)
                        Text(workspace.name, style = MaterialTheme.typography.bodyLarge)
                    }
                }
            }
        },
        confirmButton = {},
        dismissButton = { TextButton(onClick = onDismiss) { Text("Cancel") } },
    )
}
