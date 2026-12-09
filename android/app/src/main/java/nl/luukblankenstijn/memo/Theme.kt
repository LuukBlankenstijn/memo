package nl.luukblankenstijn.memo

import android.content.Context
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.dynamicDarkColorScheme
import androidx.compose.material3.dynamicLightColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.platform.LocalContext
import memo.tokens.ColorRole

enum class Palette(val label: String) { WALLPAPER("Wallpaper"), TOKYO_NIGHT("Tokyo Night") }

private fun tokyoNightDark(): ColorScheme {
    val surface = Color(0xFF1F2335)
    val raised = Color(0xFF2C314A)
    return darkColorScheme(
        primary = Color(0xFF7A88CF),
        onPrimary = surface,
        primaryContainer = lerp(raised, Color(0xFF7A88CF), 0.35f),
        onPrimaryContainer = Color(0xFFC0CAF5),
        secondary = Color(0xFFD7729F),
        onSecondary = surface,
        secondaryContainer = lerp(raised, Color(0xFF7A88CF), 0.25f),
        onSecondaryContainer = Color(0xFFC0CAF5),
        tertiary = Color(0xFF9CD58A),
        onTertiary = surface,
        error = Color(0xFFF7768E),
        onError = surface,
        background = surface,
        onBackground = Color(0xFFA9B1D6),
        surface = surface,
        onSurface = Color(0xFFC0CAF5),
        onSurfaceVariant = Color(0xFFA9B1D6),
        surfaceContainerLowest = Color(0xFF181B2A),
        surfaceContainerLow = lerp(surface, raised, 0.5f),
        surfaceContainer = raised,
        surfaceContainerHigh = lerp(raised, Color(0xFF4B517A), 0.35f),
        surfaceContainerHighest = lerp(raised, Color(0xFF4B517A), 0.6f),
        outline = Color(0xFF4B517A),
        outlineVariant = lerp(raised, Color(0xFF4B517A), 0.7f),
    )
}

private fun tokyoNightLight(): ColorScheme {
    val surface = Color(0xFFF0F2F7)
    val raised = Color(0xFFDBDFEA)
    return lightColorScheme(
        primary = Color(0xFF4E70C2),
        onPrimary = surface,
        primaryContainer = lerp(raised, Color(0xFF4E70C2), 0.25f),
        onPrimaryContainer = Color(0xFF2A3A66),
        secondary = Color(0xFF85539C),
        onSecondary = surface,
        secondaryContainer = lerp(raised, Color(0xFF4E70C2), 0.18f),
        onSecondaryContainer = Color(0xFF2A3A66),
        tertiary = Color(0xFF4C663B),
        onTertiary = surface,
        error = Color(0xFFE55561),
        onError = surface,
        background = surface,
        onBackground = Color(0xFF444B6A),
        surface = surface,
        onSurface = Color(0xFF343A55),
        onSurfaceVariant = Color(0xFF444B6A),
        surfaceContainerLowest = Color.White,
        surfaceContainerLow = lerp(surface, Color.White, 0.5f),
        surfaceContainer = Color.White,
        surfaceContainerHigh = lerp(surface, raised, 0.5f),
        surfaceContainerHighest = raised,
        outline = Color(0xFFA4A8B7),
        outlineVariant = Color(0xFFC8CCD8),
    )
}

enum class Appearance(val label: String) { SYSTEM("System"), LIGHT("Light"), DARK("Dark") }

@Composable
fun Appearance.isDark(): Boolean = when (this) {
    Appearance.SYSTEM -> isSystemInDarkTheme()
    Appearance.LIGHT -> false
    Appearance.DARK -> true
}

@Composable
fun MemoTheme(palette: Palette, dark: Boolean, content: @Composable () -> Unit) {
    val context = LocalContext.current
    val scheme = when (palette) {
        Palette.WALLPAPER -> if (dark) dynamicDarkColorScheme(context) else dynamicLightColorScheme(context)
        Palette.TOKYO_NIGHT -> if (dark) tokyoNightDark() else tokyoNightLight()
    }
    MaterialTheme(colorScheme = scheme, content = content)
}

fun ColorRole.color(scheme: ColorScheme): Color = when (this) {
    ColorRole.Primary -> scheme.primary
    ColorRole.OnPrimary -> scheme.onPrimary
    ColorRole.PrimaryContainer -> scheme.primaryContainer
    ColorRole.OnPrimaryContainer -> scheme.onPrimaryContainer
    ColorRole.Secondary -> scheme.secondary
    ColorRole.OnSecondary -> scheme.onSecondary
    ColorRole.SecondaryContainer -> scheme.secondaryContainer
    ColorRole.OnSecondaryContainer -> scheme.onSecondaryContainer
    ColorRole.Tertiary -> scheme.tertiary
    ColorRole.OnTertiary -> scheme.onTertiary
    ColorRole.TertiaryContainer -> scheme.tertiaryContainer
    ColorRole.OnTertiaryContainer -> scheme.onTertiaryContainer
    ColorRole.Error -> scheme.error
    ColorRole.OnError -> scheme.onError
    ColorRole.ErrorContainer -> scheme.errorContainer
    ColorRole.OnErrorContainer -> scheme.onErrorContainer
    ColorRole.Surface -> scheme.surface
    ColorRole.OnSurface -> scheme.onSurface
    ColorRole.SurfaceContainer -> scheme.surfaceContainer
    ColorRole.OnSurfaceVariant -> scheme.onSurfaceVariant
    ColorRole.OutlineVariant -> scheme.outlineVariant
}

@Composable
fun ColorRole.color(): Color = color(MaterialTheme.colorScheme)

fun Context.savedPalette(): Palette =
    Palette.entries.firstOrNull { it.name == getSharedPreferences("memo", Context.MODE_PRIVATE).getString("palette", null) }
        ?: Palette.WALLPAPER

fun Context.savedAppearance(): Appearance =
    Appearance.entries.firstOrNull { it.name == getSharedPreferences("memo", Context.MODE_PRIVATE).getString("appearance", null) }
        ?: Appearance.SYSTEM
