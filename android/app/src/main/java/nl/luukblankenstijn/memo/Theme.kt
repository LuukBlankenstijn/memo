package nl.luukblankenstijn.memo

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.dynamicDarkColorScheme
import androidx.compose.material3.dynamicLightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import memo.tokens.ColorRole

@Composable
fun MemoTheme(content: @Composable () -> Unit) {
    val context = LocalContext.current
    val scheme = if (isSystemInDarkTheme()) dynamicDarkColorScheme(context) else dynamicLightColorScheme(context)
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
