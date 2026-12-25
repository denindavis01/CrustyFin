package io.github.denindavis01.crustyfin

import io.github.denindavis01.crustyfin.core.AppUpdate
import io.github.denindavis01.crustyfin.core.DownloadProgress
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.test.setMain
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class UpdatesTest {
    private val main = StandardTestDispatcher()
    private val update = AppUpdate("0.9.9", "new.apk", "", 5uL, "", emptyList())
    private val core = FakeCore()

    @Before fun before() = Dispatchers.setMain(main)

    @After fun after() = Dispatchers.resetMain()

    private fun TestScope.updates() = AppCore(core, core.events, backgroundScope, main).updates

    private fun message() = core.events.messages.tryReceive().getOrNull()

    @Test fun `each kind of APK is known by its version code`() =
        assertEquals(listOf("universal", "armeabi-v7a", "universal", "arm64-v8a"), listOf(9080, 9081, 9082, 9083).map(::apkKind))

    @Test fun `opening the app shows a new version and says nothing when GitHub can't be reached`() = runTest(main) {
        val updates = updates()
        core.newest = { throw failure("No connection") }
        updates.appOpened()
        assertNull(message())
        assertFalse(updates.open)
        core.newest = { update }
        updates.appOpened()
        assertTrue(updates.open)
        assertEquals(update, updates.found)
    }

    @Test fun `looking in Settings says how it went`() = runTest(main) {
        val updates = updates()
        updates.check()
        runCurrent()
        assertTrue(updates.isNewest)
        core.newest = { throw failure("No connection") }
        updates.check()
        runCurrent()
        assertEquals("No connection", message()?.text)
        assertFalse(updates.isNewest || updates.checking || updates.open)
    }

    @Test fun `a download counts, is made once, and can be tried again`() = runTest(main) {
        val updates = updates()
        core.newest = { update }
        updates.check()
        runCurrent()
        val end = CompletableDeferred<String>()
        var downloads = 0
        core.downloads = { heard: DownloadProgress ->
            downloads++
            heard.onProgress(42u)
            end.await()
        }
        updates.download()
        updates.download()
        runCurrent()
        assertEquals(1 to 42, downloads to updates.progress)
        end.completeExceptionally(failure("Damaged"))
        runCurrent()
        assertEquals("Damaged", updates.problem)
        assertNull(updates.progress)
        core.downloads = { "new.apk" }
        updates.download()
        runCurrent()
        assertNull(updates.problem)
        assertEquals("new.apk", updates.ready?.name)
    }
}
