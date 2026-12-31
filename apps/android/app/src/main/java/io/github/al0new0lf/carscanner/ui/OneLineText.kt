package io.github.al0new0lf.carscanner.ui

import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.wrapContentHeight
import androidx.compose.foundation.text.TextAutoSize
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp

/**
 * Text on one line, such as the name of a live value. If it is larger than normal, it shrinks to its normal size, if
 * it must, before it is cut. The line stays as high then, so that tiles side by side do too.
 */
@Composable
fun OneLineText(
    text: String,
    modifier: Modifier = Modifier,
    style: TextStyle = MaterialTheme.typography.labelLarge,
    color: Color = MaterialTheme.colorScheme.onSurfaceVariant,
) {
    val measurer = rememberTextMeasurer()
    with(LocalDensity.current) {
        val normalSize = MaterialTheme.typography.labelLarge.fontSize.value.dp.toSp()
        val canShrink = style.fontSize > normalSize
        Text(
            text,
            modifier = if (canShrink) {
                val fullHeight = measurer.measure(text, style, maxLines = 1).size.height.toDp()
                modifier.height(fullHeight).wrapContentHeight()
            } else {
                modifier
            },
            color = color,
            autoSize = if (canShrink) TextAutoSize.StepBased(normalSize, style.fontSize) else null,
            overflow = TextOverflow.Ellipsis,
            maxLines = 1,
            style = style,
        )
    }
}
