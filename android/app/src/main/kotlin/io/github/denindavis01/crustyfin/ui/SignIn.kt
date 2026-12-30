package io.github.denindavis01.crustyfin.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import androidx.lifecycle.viewmodel.compose.viewModel
import io.github.denindavis01.crustyfin.AppCore
import io.github.denindavis01.crustyfin.R
import io.github.denindavis01.crustyfin.core.Accounts
import io.github.denindavis01.crustyfin.core.Profile
import io.github.denindavis01.crustyfin.core.PublicUser
import io.github.denindavis01.crustyfin.core.Server
import io.github.denindavis01.crustyfin.forPeople
import io.github.denindavis01.crustyfin.tr
import io.github.denindavis01.crustyfin.trf
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

sealed interface SignInStep {
    /** Choose a saved server or profile. */
    data object Start : SignInStep
    data object Address : SignInStep
    data class User(val serverId: String) : SignInStep
    data class Code(val serverId: String, val code: String) : SignInStep
}

/** With [link] the profile joins the Unified Library; otherwise it becomes the signed-in one. */
class SignInModel(private val core: AppCore, first: SignInStep, private val link: Boolean) : ViewModel() {
    var step by mutableStateOf(first)
        private set
    var problem by mutableStateOf<String?>(null)
        private set
    var busy by mutableStateOf(false)
        private set
    var done by mutableStateOf(false)
        private set
    var people by mutableStateOf(emptyList<PublicUser>())
        private set
    private val steps = mutableListOf<SignInStep>()
    private var work: Job? = null

    init {
        (first as? SignInStep.User)?.let { listPeople(it.serverId) }
    }

    fun go(next: SignInStep) {
        steps += step
        show(next)
    }

    /** Goes back a step, or returns false on the first one. */
    fun back(): Boolean {
        show(steps.removeLastOrNull() ?: return false)
        return true
    }

    private fun show(next: SignInStep) {
        work?.cancel()
        problem = null
        busy = false
        step = next
        if (next is SignInStep.User) listPeople(next.serverId)
    }

    private fun listPeople(serverId: String) {
        people = emptyList()
        // Servers may keep this list to themselves; typing the name always works.
        viewModelScope.launch { runCatching { core.ask { publicUsers(serverId) } }.onSuccess { people = it } }
    }

    fun connect(address: String, other: String) = attempt {
        val id = core.ask { addServer(address.trim(), other.trim(), "") }
        go(SignInStep.User(id))
    }

    fun signIn(serverId: String, name: String, password: String) = attempt {
        core.ask { signIn(serverId, name.trim(), password, link) }
        finish()
    }

    /** Someone who adds a server's libraries to theirs wants to see them. */
    private suspend fun finish() {
        if (link) core.ask { if (!accounts().unified) setUnifiedLibrary(true) }
        done = true
    }

    fun switchTo(profile: Profile) = attempt {
        core.ask { switchProfile(profile.serverId, profile.userId) }
        done = true
    }

    fun quickConnect(serverId: String) = attempt {
        val request = core.ask { quickConnect(serverId) }
        steps += step
        step = SignInStep.Code(serverId, request.code())
        try {
            // Runs until it is approved elsewhere, or this step is left.
            core.ask { request.finish(link) }
        } catch (e: Exception) {
            if (e !is CancellationException) step = steps.removeAt(steps.lastIndex)
            throw e
        }
        finish()
    }

    private fun attempt(what: suspend () -> Unit) {
        work?.cancel()
        problem = null
        busy = true
        work = viewModelScope.launch {
            try {
                what()
                busy = false
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                problem = e.forPeople()
                busy = false
            }
        }
    }
}

@Composable
fun SignInScreen(
    core: AppCore,
    accounts: Accounts,
    serverId: String? = null,
    link: Boolean = false,
    expired: Profile? = null,
    onDownloads: (() -> Unit)? = null,
    onDone: (() -> Unit)? = null,
) {
    val model = viewModel(key = "sign-in/${expired?.userId}") {
        val start = when {
            expired != null -> SignInStep.User(expired.serverId)
            serverId != null -> SignInStep.User(serverId)
            accounts.servers.isEmpty() || link -> SignInStep.Address
            else -> SignInStep.Start
        }
        SignInModel(core, start, link)
    }
    if (model.done) {
        androidx.compose.runtime.LaunchedEffect(Unit) { onDone?.invoke() }
        return
    }
    BackHandler(model.step != SignInStep.Start || onDone != null) { if (!model.back()) onDone?.invoke() }
    Box(Modifier.fillMaxSize().systemBarsPadding().imePadding(), Alignment.Center) {
        Column(
            Modifier.widthIn(max = 460.dp).fillMaxWidth().verticalScroll(rememberScrollState()).padding(horizontal = 24.dp, vertical = 28.dp),
            Arrangement.spacedBy(12.dp),
        ) {
            when (val step = model.step) {
                SignInStep.Start -> Start(model, accounts, adding = onDone != null)
                SignInStep.Address -> Address(model, accounts)
                is SignInStep.User -> User(model, accounts.servers.find { it.id == step.serverId }, step.serverId, expired, link)
                is SignInStep.Code -> Code(step.code) { model.back() }
            }
            if (onDownloads != null) PillButton(tr("Open Downloads"), onDownloads, Modifier.offset(x = (-3).dp), R.drawable.ic_hard_drive)
            model.problem?.let {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Glyph(R.drawable.ic_alert_circle, colors.error)
                    Label(it, color = colors.error, lines = 5)
                }
            }
        }
    }
}

@Composable
private fun Start(model: SignInModel, accounts: Accounts, adding: Boolean) {
    val focus = rememberFocusKeeper(accounts)
    Label(if (adding) tr("Add a profile") else tr("Welcome back"), style = fonts.title)
    // Settings already lists the profiles to switch to.
    val ready = if (adding) emptyList() else accounts.profiles.filter { it.signedIn }
    if (ready.isNotEmpty()) {
        Label(tr("Continue as"), color = colors.textSecondary)
        ready.forEachIndexed { i, profile ->
            val server = accounts.servers.find { it.id == profile.serverId }?.label.orEmpty()
            Line(profile.name, server, Modifier.keepsFocus(focus, "profile/$i", i == 0), R.drawable.ic_user) { model.switchTo(profile) }
        }
    }
    Label(tr("Sign in to"), Modifier.padding(top = 6.dp), color = colors.textSecondary)
    accounts.servers.forEachIndexed { i, server ->
        Line(server.label, server.chosenAddress ?: server.address, Modifier.keepsFocus(focus, "server/$i", ready.isEmpty() && i == 0), R.drawable.ic_server) {
            model.go(SignInStep.User(server.id))
        }
    }
    Line(tr("Another server"), tr("Type its address"), Modifier.keepsFocus(focus, "add"), R.drawable.ic_plus) { model.go(SignInStep.Address) }
}

@Composable
private fun ColumnScope.Address(model: SignInModel, accounts: Accounts) {
    var address by rememberSaveable { mutableStateOf("") }
    var other by rememberSaveable { mutableStateOf("") }
    var more by rememberSaveable { mutableStateOf(false) }
    val focus = rememberFocusKeeper(Unit)
    val connect = { if (address.isNotBlank() && !model.busy) model.connect(address, other) }
    Label(if (accounts.servers.isEmpty()) tr("Welcome to CrustyFin") else tr("Add a server"), style = fonts.title)
    Label(tr("Enter your Jellyfin server's address, like 192.168.1.10:8096 or jellyfin.example.com."), color = colors.textSecondary, lines = 3)
    Field(
        tr("Server address"), address, { address = it }, Modifier.fillMaxWidth().keepsFocus(focus, "address", first = true),
        type = KeyboardType.Uri, action = if (more) ImeAction.Next else ImeAction.Go, onDone = if (more) null else connect,
    )
    if (more) {
        Label(tr("CrustyFin uses whichever of the two answers."), style = fonts.small, color = colors.textMuted, lines = 2)
        Field(
            tr("Second address, for home or away"), other, { other = it }, Modifier.fillMaxWidth().keepsFocus(focus, "other"),
            type = KeyboardType.Uri, action = ImeAction.Go, onDone = connect,
        )
    }
    val main = remember { FocusRequester() }
    Row(Modifier.offset(x = (-3).dp).downTo(main), Arrangement.spacedBy(5.dp), Alignment.CenterVertically) {
        PillButton(tr("Connect"), connect, Modifier.focusRequester(main), filled = true, enabled = address.isNotBlank() && !model.busy)
        if (!more) {
            PillButton(tr("Add a second address"), {
                more = true
                focus.moveTo("other")
            })
        }
        if (model.busy) Working()
    }
}

@Composable
private fun User(model: SignInModel, server: Server?, serverId: String, expired: Profile?, link: Boolean) {
    var name by rememberSaveable { mutableStateOf(expired?.name.orEmpty()) }
    var password by remember { mutableStateOf("") }
    val focus = rememberFocusKeeper(Unit)
    val signIn = { if (name.isNotBlank() && !model.busy) model.signIn(serverId, name, password) }
    Label(if (expired != null) tr("Sign in again") else server?.label ?: tr("Sign in"), style = fonts.title)
    Label(
        when {
            expired != null -> trf("{} no longer accepts the saved sign-in.", server?.label ?: tr("The server"))
            link -> tr("The profile you sign in with adds its libraries to yours.")
            else -> server?.run { chosenAddress ?: address }.orEmpty()
        },
        color = colors.textSecondary, lines = 3,
    )
    if (model.people.isNotEmpty()) {
        LazyRow(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            items(model.people, { it.id }) { person ->
                Column(
                    Modifier.pressable(CardShape, { name = person.name }).width(76.dp).padding(6.dp),
                    Arrangement.spacedBy(6.dp), Alignment.CenterHorizontally,
                ) {
                    Avatar(person.image, 52)
                    Label(person.name, style = fonts.small, color = if (person.name == name) colors.text else colors.textMuted)
                }
            }
        }
    }
    Field(tr("Username"), name, { name = it }, Modifier.fillMaxWidth())
    Field(
        tr("Password"), password, { password = it }, Modifier.fillMaxWidth(),
        type = KeyboardType.Password, action = ImeAction.Go, onDone = signIn,
    )
    val main = remember { FocusRequester() }
    Row(Modifier.offset(x = (-3).dp).downTo(main), Arrangement.spacedBy(5.dp), Alignment.CenterVertically) {
        PillButton(tr("Sign in"), signIn, Modifier.focusRequester(main), filled = true, enabled = name.isNotBlank() && !model.busy)
        // Typing a password with a remote is slow, so a TV starts here.
        PillButton("Quick Connect", { model.quickConnect(serverId) }, Modifier.keepsFocus(focus, "quick", first = true), enabled = !model.busy)
        if (model.busy) Working()
    }
    if (expired != null) PillButton(tr("Use another profile"), { model.go(SignInStep.Start) }, Modifier.offset(x = (-3).dp))
}

@Composable
private fun Code(code: String, onCancel: () -> Unit) {
    val focus = rememberFocusKeeper(Unit)
    Label("Quick Connect", style = fonts.title)
    Label(
        tr("On a device where you're signed in to Jellyfin, open your profile, choose Quick Connect and enter this code."),
        color = colors.textSecondary, lines = 4,
    )
    Label(code.chunked(3).joinToString(" "), Modifier.padding(vertical = 8.dp), fonts.display.copy(fontSize = 52.sp, letterSpacing = 4.sp))
    Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
        PillButton(tr("Cancel"), onCancel, Modifier.keepsFocus(focus, "cancel", first = true))
        Working()
        Label(tr("Waiting for approval"), style = fonts.small, color = colors.textMuted)
    }
}

@Composable
private fun Working() = CircularProgressIndicator(Modifier.size(20.dp), colors.textSecondary, strokeWidth = 2.dp)

@Composable
fun Avatar(image: String?, size: Int) = Box(Modifier.size(size.dp).clip(CircleShape), Alignment.Center) {
    Picture(image, size.dp, Modifier.fillMaxSize())
    if (image == null) Glyph(R.drawable.ic_user, colors.textMuted, (size * 0.42f).dp)
}

/** A line of a list: what it is, more about it, and what is at its end. */
@Composable
fun Line(
    title: String,
    detail: String,
    modifier: Modifier = Modifier,
    icon: Int? = null,
    end: @Composable () -> Unit = {},
    onClick: () -> Unit,
) = Row(
    modifier
        .pressable(CardShape, onClick, grow = 1.01f)
        .fillMaxWidth()
        .padding(horizontal = 14.dp, vertical = 12.dp),
    Arrangement.spacedBy(14.dp),
    Alignment.CenterVertically,
) {
    icon?.let { Glyph(it, colors.textSecondary, 20.dp) }
    Column(Modifier.weight(1f)) {
        Label(title, style = fonts.label)
        if (detail.isNotEmpty()) Label(detail, style = fonts.small, color = colors.textMuted, lines = 2)
    }
    end()
}
