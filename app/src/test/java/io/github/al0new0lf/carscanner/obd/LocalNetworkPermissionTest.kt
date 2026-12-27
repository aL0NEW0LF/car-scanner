package io.github.al0new0lf.carscanner.obd

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.w3c.dom.Element
import java.io.File
import javax.xml.parsers.DocumentBuilderFactory

/** Android 17 only lets an app that targets it reach a Wi-Fi adapter with the user's permission. */
class LocalNetworkPermissionTest {

    private val permission = "android.permission.ACCESS_LOCAL_NETWORK"

    /** Android reports a permission it doesn't know as denied, which would block every Wi-Fi adapter there. */
    @Test
    fun phonesBeforeAndroid17DontNeedIt() {
        for (sdk in 31..36) {
            assertNull("API $sdk", localNetworkPermission(sdk))
            assertTrue("API $sdk", isLocalNetworkAllowed(sdk) { false })
        }
    }

    @Test
    fun phonesFromAndroid17OnNeedIt() {
        for (sdk in 37..40) {
            assertEquals("API $sdk", permission, localNetworkPermission(sdk))
            assertFalse("API $sdk", isLocalNetworkAllowed(sdk) { false })
            assertTrue("API $sdk", isLocalNetworkAllowed(sdk) { it == permission })
        }
    }

    /** Without it in the manifest, Android refuses the permission without asking the user. */
    @Test
    fun theManifestDeclaresItAsLongAsTheAppTargetsAndroid17() {
        val build = File("build.gradle.kts").readText()
        val targetSdk = checkNotNull(Regex("""targetSdk\s*=\s*(\d+)""").find(build)).groupValues[1].toInt()
        val nodes = DocumentBuilderFactory.newInstance().newDocumentBuilder()
            .parse(File("src/main/AndroidManifest.xml")).getElementsByTagName("uses-permission")
        val declared = (0 until nodes.length).map { (nodes.item(it) as Element).getAttribute("android:name") }
        assertEquals("targetSdk $targetSdk", targetSdk >= 37, permission in declared)
    }
}
