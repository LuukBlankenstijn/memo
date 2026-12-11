package nl.luukblankenstijn.memo

import android.graphics.BitmapFactory
import android.util.LruCache
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.wrapContentSize
import androidx.compose.foundation.text.InlineTextContent
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.Placeholder
import androidx.compose.ui.text.PlaceholderVerticalAlign
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import memo.ffi.renderFormula

class Typeset(val image: ImageBitmap, val width: Float, val height: Float, val baseline: Float)

private class Cached(val typeset: Typeset?)

private val cache = LruCache<String, Cached>(128)

fun typeset(latex: String, fontSize: TextUnit, density: Density, color: Color): Typeset? {
    val size = with(density) { fontSize.toPx() } / density.density
    val hex = "#%06X".format(color.toArgb() and 0xFFFFFF)
    val key = "$size|${density.density}|$hex|$latex"
    cache.get(key)?.let { return it.typeset }
    val typeset = renderFormula(latex, size, density.density, hex)?.let { formula ->
        BitmapFactory.decodeByteArray(formula.png, 0, formula.png.size)?.let {
            Typeset(it.asImageBitmap(), formula.width, formula.height, formula.baseline)
        }
    }
    cache.put(key, Cached(typeset))
    return typeset
}

fun inlineFormula(typeset: Typeset, density: Density): InlineTextContent = with(density) {
    InlineTextContent(
        Placeholder(typeset.width.dp.toSp(), typeset.baseline.dp.toSp(), PlaceholderVerticalAlign.AboveBaseline),
    ) {
        Image(
            typeset.image,
            contentDescription = null,
            modifier = Modifier.wrapContentSize(Alignment.TopStart, unbounded = true)
                .size(typeset.width.dp, typeset.height.dp),
        )
    }
}

@Composable
fun FormulaBlock(latex: String) {
    val style = MaterialTheme.typography.bodyLarge
    val color = MaterialTheme.colorScheme.onSurface
    val formula = typeset(latex, style.fontSize * 1.2f, LocalDensity.current, color)
    Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.Center) {
        if (formula != null) {
            Image(formula.image, contentDescription = latex, modifier = Modifier.size(formula.width.dp, formula.height.dp))
        } else {
            Text("$$$latex$$", color = MaterialTheme.colorScheme.error, style = style.copy(fontFamily = FontFamily.Monospace))
        }
    }
}
