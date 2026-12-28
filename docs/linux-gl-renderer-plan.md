# Part 2 plan: a GPU renderer for the built-in player on Linux (#19). After round 7

Branch `feat/linux-gl-renderer`, from `origin/main` at `3dafca3`. Built as planned, with one change to the file list: the pure logic (API gates, environment variables, decoding, the software-driver check, the log matcher, the switch check and the frame-failure count) is in `src/backend/gl_policy.rs`, which builds and is tested on every platform.

| Reviewer | Round 1 | Round 2 | Round 3 | Round 4 | Round 5 | Round 6 | Round 7 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Fable | 7 | 8.5 | 9 | 9.5 | 9.5 | 9.5 | 10 |
| Astra | 7.5 | 8 | 8.5 | 9 | 9 | 9 | 9 |
| Helium | 7.5 | 8.5 | 9 | 9 | 9.5 | 9.5 | 9.5 |

After round 7, the two changes Astra and Helium listed as what would make it a 10 were applied as they described them. No eighth round checked them.

**Where the code differs from this plan** (from the code review):
- The tests have other names: `shows_the_picture_the_right_way_up_at_any_size`, `a_failure_once_the_render_context_exists_falls_back_to_software`, `a_failure_while_the_video_plays_holds_it_paused_with_the_reason` and `two_videos_can_use_the_gpu_renderer_at_once`. A fifth, `the_next_video_starts_while_the_last_one_closes`, starts a video while the last one closes.
- `gl_renderer_tone_maps_pq` was cut, as this plan allows.
- The render thread's `GlInfo` carries the renderer's name and whether the context is robust. The control thread already knows the node and the fence stub.
- GL frames are paced (`src/backend/frame_pacer.rs`). mpv hands a frame over up to 50 ms early, and the first version showed it as soon as it was read back. On the reporter's UHD 630 that takes 25 ms on average and 35 ms at most, so frames reached the window unevenly and hitched, at 60 and at 75 Hz. A thread now keeps each frame until 10 ms before mpv's `NEXT_FRAME_INFO.target_time`; the 10 ms cover the window's own delay. `render.h` calls that time microseconds, but every mpv from 0.37 on gives nanoseconds, so both are read.
- Both render loops redraw once after a pass of 150 ms or more: mpv gives up waiting for a frame after 200 ms and doesn't flag it, so the last frame before a pause or the end could stay undrawn.
- The tests upscale with `spline64`, not `spline36`. Before 0.42, mpv left two floats in each row of a 6-tap scaler's weight table unset (`reinit_scaler` in `video/out/gpu/video.c`; filled since mpv's commit `72d43dc`, in 0.42.0). On llvmpipe with Ubuntu 24.04's mpv 0.37, what those floats held blackened about half the CI runs, whole frames or thin lines. With new memory zero-filled (glibc's `MALLOC_PERTURB_=255`), every run passed, and so did every run with `spline16`, whose table has no gaps. GPUs evidently ignore the gaps: mpv's own default upscaler, `lanczos`, has them too. Users keep `spline36`.

Seven tables at the end list each finding and its fix: "What changed since round 7", and since rounds 6, 5, 4, 3, 2 and 1.

## The problem, in numbers from the reporter (UHD 630, 8C/16T, Debian 13, Mesa 25.0.7, mpv 0.40)

On Linux the built-in player uses libmpv's `sw` render API:
- Decoding is forced to copy-back.
- zimg converts frames to 1080p BGRA on the CPU.
- HDR is clipped at 100 nits.

| Configuration | Result |
| --- | --- |
| Copy-back (1.0.0 default) | 2.63–3.4 cores, about a third of frames dropped, decode headroom 1.2× |
| Software (CPU) | smooth, but 9.57 cores |
| Zero-copy VAAPI | decodes at 3.9× real time |

mpv's own `vo=gpu --gpu-api=opengl`, at 1080p output, frames dropped in 20 s:

| Options | Dropped |
| --- | --- |
| defaults | 0 |
| CrustyFin's current set | 2 |
| `--tone-mapping=bt.2390 --hdr-compute-peak=no --dscale=bilinear --cscale=bilinear` | 0 |
| gpu-next on Vulkan (`vo=gpu-next`) | 8.3 per second |

The direction is already promised in public on #19: OpenGL render API, a context on the graphics card, zero-copy VAAPI, tone mapping on, and lighter scalers.

## The two open questions, settled (all three reviewers agree)

### 1. Frames reach GPUI by a read-back at up to 1080p, not a texture shared with Vulkan

- **GPUI draws only CPU pictures on Linux,** through `RenderImage`. Its surface element exists only on macOS: `PaintSurface.image_buffer` is behind `#[cfg(target_os = "macos")]` (`scene.rs:661-662`). On Linux, blade skips every surface (`blade_renderer.rs:820-824`), and the blade context is private (`blade_context.rs:8`).
- **Sharing would mean forking GPUI.** blade 0.7.1 can already import external memory (`blade-graphics/src/lib.rs:172-183`), but it has no external semaphores, and GPUI has no element that draws an imported image.
- **The read-back is no new cost to GPUI.** The `sw` path already hands GPUI 1080p frames. Copy-back decoding and zimg are what go away.

### 2. Every libmpv release renders with `gpu`; gpu-next exists only in master

- **Releases:** mpv 0.35–0.42 render OpenGL with `render_backend_gpu`.
- **Master:** it gained gpu-next for the OpenGL and D3D11 render APIs on 2026-11-22 and made it the default. `MPV_RENDER_PARAM_RENDERER = 23` arrived with **client API 2.7** (mpv 0.43, `DOCS/client-api-changes.rst`).
- **What CrustyFin does:** it passes `RENDERER = "gpu"` only when the loaded libmpv reports API ≥ 2.7, because the reporter's gpu-next runs dropped 8.3 frames/s.
- **Windows:** `d3d11` would move to gpu-next once its bundled libmpv reaches 0.43. That's a separate decision.

## A known mpv bug on 0.40 and 0.41: one GL fence leaked per frame

### The facts

- **Where:** with the libmpv OpenGL render API, `ra_gl_ctx_submit_frame` creates a `GLsync` for every frame (`video/out/opengl/context.c:235-239` at v0.40.0). Only `ra_gl_ctx_swap_buffers` deletes it (`:293-296`), and libmpv never calls that.
- **Which versions:** 0.39 skipped the fence for external swapchains (`:247`). 0.40 and 0.41 don't skip it. 0.42 does again (`:245`, commit `f74adc4`, fixing mpv #17217). 0.40 and 0.41 are the only releases at client API 2.5 (`client.h:251`).
- **Who has it:** Debian 13's `mpv 0.40.0-3+deb13u1` doesn't patch it, so the reporter's machine has the bug.
- **It's bounded by one session.** `ra_gl_ctx_uninit` doesn't delete the fences either, so they go when the session's EGL context is destroyed. The worst case is the longest single film: 3 hours is about 259,000 fences at 24 fps, or 648,000 at 60 fps.
- **The effect upstream:** mpv #17217 (a Raspberry Pi 4 with v3d, mpv 0.41, also seen on Debian 13) shows file descriptors growing until rendering breaks. On Intel and AMD a fence probably pins a kernel syncobj and a request object rather than a file descriptor. Its size there is unknown, and a result on Intel (iris) says nothing about AMD (radeonsi). The Linux release is x86_64 only, so v3d isn't shipped.

### The workaround, on API 2.5 only

- **A `glFenceSync` stub that returns NULL,** handed to mpv through the existing `get_proc_address` wrapper. mpv skips a NULL fence (`context.c:235-238`).
  - Hiding the function instead would fail mpv's GL setup on a 3.2+ context (`common.c:617-621`). A stub that returns NULL doesn't.
- **The stub touches only the leaking fence.** Fable and Astra searched the whole 0.40 and 0.41 trees:
  - **Where fences are made:** only in `context.c` (the leak) and `ra_gl.c`.
  - **What `ra_gl.c` fences:** only host-mapped buffers (`:543-548`), which it polls in `gl_buf_poll` (`:657-675`).
  - **Who makes host-mapped buffers:** in the `gpu` renderer, only direct rendering (`video.c:4289`). The PBO upload pool uses `host_mutable` buffers (`gpu/utils.c:128-138`), which get no fence.
  - **Direct rendering needs `MPV_RENDER_PARAM_ADVANCED_CONTROL`** (`vo_libmpv.c:184-185`, `:212-213`). Without it, `get_image` returns NULL (`:656-665`). CrustyFin never passes it, so no vendor gets direct rendering on this path.
- **Two guards keep it that way:**
  - `vd-lavc-dr=no` is set alongside the stub. It changes nothing today.
  - A comment at the parameter list says `ADVANCED_CONTROL` must never be passed while the stub is active. Parking the render thread relies on that too.
- **Why the stub is the default on API 2.5, not a fallback:** the leak is certain from the source, its size on AMD can't be measured here, and the stub has no other effect.
- **In the test builds only,** `CRUSTYFIN_GL_FENCE_STUB=0` turned it off, so the reporter could measure the leak itself. The variable was removed before merge (2026-12-28).

### The decision rule, from runs A and C (before merge)

- **The runs:** A (GPU renderer, stub on) and C (software renderer) run for 20 minutes each, on the same build, file and machine, with nothing else running. L (stub off) is optional and only measures the leak.
- **Warm-up first:** before each run, play any video for a few seconds and close it, then take the baseline fd count.
  - Mesa opens its own DRM fd for each EGL display (`platform_device.c:277-283`) and closes it only when the display is destroyed (`egl_dri2.c:968-986`).
  - CrustyFin caches the display for the life of the process, so without a warm-up that one fd would look like a leak.
- **Each run records,** at 0, 10 and 20 minutes:
  - the fd count,
  - `VmRSS`,
  - `Slab`, `SReclaimable` and `SUnreclaim`,
  - frames rendered, read by hand from the stats overlay (a running total).
- **Medians, not single readings,** for the `/proc` counters: at each point, 11 samples one second apart, and the median is used.
  - A single 1080p BGRA frame is 7.9 MiB, and Linux keeps each replaced frame until the third presentation callback (`inbuilt_player_view.rs:6893-6911`), so one reading can swing by a frame or more.
  - The reporter's instructions include a short shell script that takes the samples and prints the medians. It isn't committed.
  - The frame count is read once, halfway through each sampling window.
  - Two medians can still differ by one frame; rule 4's repeat absorbs that.
- **After closing the video:** the fd count again.
- **Only the 10→20 minute change counts,** because the demuxer cache is still filling during the first 10 minutes.

The rules:
1. **A passes** when both hold:
   - **Fds:** the count changes by no more than 5 between 10 and 20 minutes, and after closing it is within 5 of the warm baseline. Closing sends a stop report and a refresh (`inbuilt_player_view.rs:1548`, `app_state.rs:3123-3125`), so idle HTTP sockets can differ by one or two. A real fence fd leak would be thousands.
   - **Memory:** A's growth in `VmRSS + SUnreclaim` over 10→20 minutes, minus C's growth over the same window, stays under 7 MiB. That's 128 MiB over a 3-hour film, scaled by time (both runs play the same file at the same frame rate).
   - `SReclaimable` is recorded but not judged, because caches move it without any leak.
2. **If A passes, the stub stays** on API 2.5, for every driver.
3. **If L was run,** the fence cost per frame is `growth in L / frames in L − growth in A / frames in A`, with each run divided by its own frame count, over `VmRSS + SUnreclaim`. It goes into the CHANGELOG note as the measured cost on Intel.
4. **If A fails,** A and C are run again.
   - **If it fails again,** the counters show which part grows (fds, `VmRSS` or slab).
     - A runs with the stub on, so the cause isn't the fences, and nothing yet ties it to API 2.5.
     - Until the cause is known, the GL renderer starts off on API 2.5 as the interim default, and `CRUSTYFIN_GPU_RENDERER=1|on|yes|true` turns it on.
   - A three-way setting (Auto / GPU / Software) would be a follow-up.

**Result (2026-12-28, UHD 630, mpv 0.40, build `d6f4b5f`): A passes, so the stub stays.** Medians in kB:

| Run | Fds: before, 10 min, 20 min, after closing | `VmRSS` at 0 / 10 / 20 min | `SReclaimable` at 0 / 10 / 20 min | `SUnreclaim` at 0 / 10 / 20 min |
| --- | --- | --- | --- | --- |
| A | 67, 86, 86, 67 | 2629352 / 2776312 / 2795856 | 1138392 / 1138384 / 1138384 | 357740 / 357648 / 357728 |
| C | 65, 81, 81, 63 | 2706632 / 2962480 / 3013916 | 1138376 / 1138376 / 1138376 | 357844 / 357820 / 357708 |
| L | 68, 85, 85, 67 | 2647672 / 2781836 / 2777668 | 1138724 / 1148676 / 1158756 | 357604 / 360580 / 363608 |

- **Memory over 10→20 min** (`VmRSS + SUnreclaim`): A +19.2 MiB, C +50.1 MiB, so A minus C is −31 MiB, under the 7 MiB limit.
- **C is a weaker baseline than planned:** the software renderer dropped about half its frames, so the two runs didn't draw at the same rate. L supports the result: it is the same GPU renderer, and its sum fell by 1.1 MiB.
- **Rule 3's metric was wrong.** The leak is in slab, mostly `SReclaimable`, which that metric leaves out. Over both slab counters, L minus A is 25.4 MiB in 20 minutes: about 0.9 kB per frame at 23.976 fps, or 80 MB an hour. It was measured once, and the counters cover the whole system.
- **The window took few of the frames in these runs** (A 37 %, C 46 %, L 75 %, where the short runs had 94–99 %), because the screen went dark and the compositor stopped asking the window to draw. The reporter had started CrustyFin over SSH, where it can't hold an idle inhibitor. Started from the desktop, it holds one for both idle and suspend.
- **So A's 10→20 min covers mpv's rendering and the read-back, not the window.** L covers the window as well: it drew again for most of those 10 minutes, and memory didn't grow.

## Design

### When the GL renderer is tried

Linux only (`#[cfg(target_os = "linux")]`). All of these must hold:
1. It's a video session.
2. The setting **GPU video renderer** is on (the default), and `CRUSTYFIN_GPU_RENDERER` isn't `0`, `off`, `no` or `false`.
3. The loaded libmpv reports client API ≥ 2.1 (mpv 0.36+), for the `hwdec` priority list. In practice the glibc 2.39 floor means mpv 0.37 or newer.
4. **`gl_render_node()`,** new in `src/platform/hwdec.rs`, returns a node. It leaves `has_vaapi` unchanged.
   - It lists `/dev/dri/renderD*` sorted by number.
   - It skips nodes whose `/sys/class/drm/<node>/device/vendor` is unreadable or `0x10de`.
   - It returns the first node that opens with `O_RDWR | O_CLOEXEC`, as an `OwnedFd` with its path.
5. The GL renderer hasn't failed at the renderer level earlier in this run (a process-wide flag).

6. Decoding isn't set to **Software (CPU)**. The GL renderer would have to upload every decoded picture. On the reporter's UHD 630 that took about 30 ms per 4K frame and made nearly all of them late, while the software renderer kept up (2026-12-28).

Otherwise: `sw`, exactly as today.

### One owner: the render thread

`cf-mpv-render` owns the EGL context, the GL objects, the mpv render context and the update-callback registration.

**0. Before `mpv_initialize`, nothing changes.** Today's pre-init block (`inbuilt_player.rs:1286-1309`) stays as it is: the `sw` `hwdec` mapping and `SW_SCALER_OPTIONS`, `SCALER_OPTIONS`, tone mapping, the `target-*` options, `background` and `keep-open`. So `hwdec` is never left at mpv's default, and a fallback session is set up exactly like today's.

**1. Control thread,** after `mpv_initialize` and the observers:
- Set **only** `gpu-hwdec-interop`, because it must come before the render context exists. libmpv loads interops at creation (`libmpv_gpu.c:91`). A named interop sets `loading_done`, so nothing else loads later (`hwdec.c:286`, `:302`).
  - It's `vaapi` when the mapped `hwdec` can use zero-copy VAAPI, so the CUDA interop doesn't wake an NVIDIA card (`hwdec_cuda.c:82-84`). That covers the `vaapi` and `auto-safe` choices.
  - It's `no` for `no` and for copy-only choices.
  - mpv validates the value against the interops it was built with. **If `vaapi` is rejected, set `no`.** Left at `auto`, libmpv would load every interop, CUDA included (`hwdec.c:268-271`). If `no` is rejected too, log it and continue.
- Spawn `cf-mpv-render`, passing:
  - the mpv handle and the API,
  - the node path and the raw fd (the `OwnedFd` stays with the control thread),
  - an `Arc<RenderSignal>`,
  - the session's `Arc<AtomicBool>` `renderer_failed`,
  - a one-shot result channel.
- Wait for the result.
  - **No timeout.** A driver that hangs in setup would block the control thread, and then `shutdown()` on the UI thread. A timeout can't safely fall back, because the core allows only one render context and the render thread might still create one. This risk is accepted and written in the code.
  - If the spawn fails, use `sw`.

**2. Render thread setup** builds a `GlSession`, whose `Drop` frees everything in order:
- **EGL display:** cached per node in `OnceLock<Mutex<HashMap<PathBuf, EGLDisplay>>>` and never terminated. `libEGL.so.1` stays loaded for the life of the process, through `libloading`, with no new crates.
  - **Client extensions** (`eglQueryString(EGL_NO_DISPLAY, EGL_EXTENSIONS)`): `EGL_EXT_platform_device`, `EGL_EXT_device_enumeration` and `EGL_EXT_device_query`.
  - **Device extension:** for each device from `eglQueryDevicesEXT`, `eglQueryDeviceStringEXT(dev, EGL_EXTENSIONS)` must list `EGL_EXT_device_drm_render_node`. Then `eglQueryDeviceStringEXT(dev, EGL_DRM_RENDER_NODE_FILE_EXT)` must equal the chosen path.
  - A `NULL` node string, as on Mesa's software device, means no match, not an error.
  - The display comes from `eglGetPlatformDisplay(EGL_PLATFORM_DEVICE_EXT, dev, …)`.
  - There's no surfaceless platform. If no device matches, the session uses `sw`.
- **Context:**
  - `eglBindAPI(EGL_OPENGL_API)` on this thread.
  - `EGL_KHR_no_config_context` if available, otherwise a config with `EGL_RENDERABLE_TYPE = EGL_OPENGL_BIT` and `EGL_SURFACE_TYPE = 0`.
  - `EGL_KHR_surfaceless_context` is required.
  - **Low priority,** with `EGL_IMG_context_priority`: `EGL_CONTEXT_PRIORITY_LEVEL_IMG = EGL_CONTEXT_PRIORITY_LOW_IMG`, so that the window and the desktop draw first. On the reporter's UHD 630 the window got only about 231 of 300 refreshes in 5 s while mpv's 17 ms jobs ran (2026-12-28). The driver may ignore it, so the log names the priority the context really has. If creation fails with it, retry without.
  - Desktop GL core 3.3 first, then any desktop GL.
  - **Robustness, for desktop GL:** on EGL 1.5, `EGL_CONTEXT_OPENGL_ROBUST_ACCESS = TRUE` with `EGL_CONTEXT_OPENGL_RESET_NOTIFICATION_STRATEGY = EGL_LOSE_CONTEXT_ON_RESET`. On EGL 1.4 with `EGL_KHR_create_context`, the `_KHR` flag bit and attribute. (The `EXT_create_context_robustness` strategy attribute formally covers GLES only.) If creation fails with them, retry without.
    - With robustness, a GPU reset reports `GL_CONTEXT_LOST` and `glGetGraphicsResetStatus` (core 4.5, or the `ARB`/`KHR` form) turns non-zero. Without it, a reset during playback is reported only through the counted failures. The context is made current once, so `eglMakeCurrent` can't detect a reset during playback.
    - The trade: a GPU hang that Mesa might have recovered from becomes the fatal path. That's accepted.
  - The context is made current once and stays current on this thread until `Drop`.
  - GL functions come from `eglGetProcAddress`. A missing one fails setup.
- **Software GL is rejected** when `GL_RENDERER` is NULL, equals "Software Rasterizer" or "Mesa X11", or contains llvmpipe, softpipe, swrast or zink. That's mpv's own list (`video/out/opengl/common.c:36-48`) plus swrast and zink.
  - This check is mandatory. Mesa 25 refuses software for a hardware device (`platform_device.c:287-301`), but Mesa 24.0.9 doesn't, and switches `virtio_gpu` and `vgem` to `kms_swrast`. The name check is the guard there.
  - Only tests skip it, through an explicit test parameter that also bypasses `gl_render_node()`: `render_fd = -1`, and the device chosen is the one listing `EGL_MESA_device_software`.
- **GL error drains** are bounded (at most 16 reads), and `GL_CONTEXT_LOST` is fatal the first time it's seen.
- **mpv render context:**

  | Parameter | Value |
  | --- | --- |
  | `API_TYPE` | `"opengl"` |
  | `OPENGL_INIT_PARAMS` | `{get_proc_address: wrapper(ctx, name)}`: `eglGetProcAddress(name)`, except `glFenceSync` on API 2.5, which gets the stub |
  | `DRM_DISPLAY_V2` | `{fd: -1, crtc_id: -1, connector_id: -1, atomic_request_ptr: null, render_fd}` |
  | `RENDERER` | `"gpu"`, on API ≥ 2.7 only |
  | `ADVANCED_CONTROL` | never passed. The fence stub and parking rely on that. |

  Afterwards, drain `glGetError()`: VAAPI format probing can leave errors (`hwdec_vaapi.c:547`). Then turn the `Arc<RenderSignal>` into a raw pointer and pass it to `set_update_callback`.
- **Test render:**
  1. Clear a 64×64 FBO to magenta.
  2. Drain GL errors.
  3. Run `mpv_render_context_render`.
  4. Bind our FBO again (mpv's clear leaves framebuffer 0 bound, `ra_gl.c:678-698`).
  5. Check that it's complete, then read it back.

  It passes when every pixel is opaque black and `glGetError()` is clear.
- **Result:** the thread sends `Ok(GlInfo {renderer string, node, fence_stub})` or `Err(reason)`. On `Err`, it drops the `GlSession` and exits.
- **After sending `Ok`,** the thread creates its `RenderExit` guard. It's declared after the `GlSession`, so it drops first: the control thread hears of an exit before `mpv_render_context_free` runs.

**3. Control thread, on `Ok`:**
- Set the GL options (below): `hwdec`, `vaapi-device`, the scalers, tone mapping, and `vd-lavc-dr=no` when the stub is active.
- `loadfile`.

Because these options are set only after `Ok`, a fallback session is identical to a normal `sw` session.

**On `Err`, a closed channel or a panic during setup:**
- Join the render thread.
- **If the session was abandoned** (below), stop here. The GL render context is still registered, so the core can't take a `sw` one. The control thread sets the process flag and the renderer error, then takes the abandoned teardown. Starting the video again uses `sw` on a new core.
- Otherwise, create the `sw` render context on the same core. The free cleared the main context, and no video output exists before `loadfile` (`vo_libmpv.c:220`, `:259`).
- Call `use_software_renderer_options`.
- Spawn today's `sw` render thread.

`gpu-hwdec-interop` stays set on that session, but only `gl_video_init_hwdecs` reads it (`video.c:4363`), and the `sw` backend never calls that.

**`GlSession::drop`** (it also runs on unwind, since release builds use `panic = unwind`):
1. **Is our context current?** It stays current from setup on, and a lost context stays current too. If `eglGetCurrentContext()` isn't ours (not reachable by construction), call `eglMakeCurrent` and record whether it worked.
2. If the render context isn't null: unset the update callback (`set_update_callback(ctx, None, null)` takes `update_lock`, and `update()` runs under the same lock, so no callback runs after it, `vo_libmpv.c:120-127`, `:230-239`). Then, if the callback pointer isn't null, reclaim the `Arc`.
3. If the render context isn't null: `mpv_render_context_free`.
4. Delete the FBO and the texture.
5. Release the context and destroy it.

Steps 2–5 run only when our context is current. On a lost context, GL calls in steps 3–4 report `GL_CONTEXT_LOST` and do nothing (`KHR_robustness`).

**If our context can't be made current and no mpv render context exists** (the first bind during setup failed, or creation failed before `mpv_render_context_create`): `Drop` destroys the EGL context, which is legal when it isn't current, and setup returns `Err`. That takes the normal `sw` fallback on the same core, since nothing is registered with mpv.

**If our context can't be made current and the mpv render context exists,** the session is **abandoned** rather than freed:
- **Why not free:** freeing would be undefined behaviour (`render.h:67-70`).
- **Why not destroy the core:** destroying it with a render context still set calls `abort()` (`client.c:195-199`).
- **What happens:**
  - `Drop` calls nothing on mpv or GL. It logs an error, sets the session's `abandoned` flag, and leaks the callback `Arc`, the render context and the EGL context, so a late callback still finds valid memory.
  - The control thread sends `stop` and stops log messages.
  - Then it leaks the mpv handle, the `OwnedFd` and a clone of the `Arc<LibMpvApi>` instead of calling `mpv_terminate_destroy`. The `Arc` matters most: `LibMpvApi` owns the `Library` (`inbuilt_player.rs:144-145`), and dropping the last reference would unload libmpv while the core's thread still runs its code (`client.c:589-623`).
  - The process keeps one idle core.
- **It can't happen by design,** because nothing on the render thread rebinds after setup. This keeps even that case defined.

**Control thread teardown:**
1. Clear `mpv_cell`.
2. Set `stop_flag` and signal.
3. Join, logging a failed join.
4. `mpv_terminate_destroy`, unless the session was abandoned (above).
5. Drop the `OwnedFd`, unless the session was abandoned.

`cleanup_early` and the setup error paths do the same. The VADisplay uses the fd until the core is gone, and `vaTerminate` doesn't close it.

**The render thread makes only `mpv_render_*` calls and `mpv_wakeup`.** It never waits on the control thread, so the wait goes only one way. `render.h:71-82` forbids the opposite direction. Fable and Helium checked `mpv_render_context_create`: it doesn't wait on the core. The free can't deadlock, because the freeing thread serves the dispatch queue itself (`vo_libmpv.c:270-286`).

### Rendering a frame

- **Each loop iteration** starts by checking `stop_flag`, then `renderer_failed` (it parks if set, below).
- **Target:** an RGBA8 texture plus an FBO, recreated only when the size changes and checked for completeness each time.
- **Size cap:** `matches!(backend, RenderBackend::Sw | RenderBackend::Gl(_))` clamps the size to `SW_RENDER_MAX` (1920×1080) at `inbuilt_player.rs:1580`. `set_target_size` alone clamps to 4K (`:849`).
- **Render:**
  1. Drain GL errors.
  2. `OPENGL_FBO {fbo, w, h, GL_RGBA8}`, `FLIP_Y = 0`, `BLOCK_FOR_TARGET_TIME = 0`.
- **Read-back:**
  1. Bind our FBO as `GL_READ_FRAMEBUFFER`, and `GL_PIXEL_PACK_BUFFER` to 0.
  2. `GL_PACK_ALIGNMENT = 4`, `GL_PACK_ROW_LENGTH = 0`.
  3. `glReadPixels(GL_BGRA, GL_UNSIGNED_BYTE)` into a fresh `Vec<u8>` for the UI.

  It's synchronous. PBOs come only if the numbers call for them.
- **Reset check:** with robustness, `glGetGraphicsResetStatus` after each frame.
- **Timing:** while the stats overlay is open, a `glFinish()` between render and read-back separates GPU render time from read-back time. Otherwise, only the combined time per frame is recorded. Without the split, the read-back time would include shader time.
- **A/V timing** (this list describes the first version; GL frames are now paced, see "Where the code differs from this plan"): unchanged from `sw` and `d3d11`, no `video-timing-offset=0`.
  - `draw_frame` fires the update callback as soon as a frame is queued (`vo_libmpv.c:500`), up to `video-timing-offset` (0.05 s) before its target time, and only then waits (`vo.c:1010-1017`).
  - That head start absorbs CrustyFin's extra hop: read-back, UI wake, GPUI's next frame and the compositor. Setting the offset to 0 would turn the whole delay into video lag.
  - Proper timing from `NEXT_FRAME_INFO.target_time`, for all three paths, is a follow-up.

### Options on the GL path, set after `Ok`

**`hwdec`,** mapped by `inbuilt_hwdec_option_for_gl`:

| Setting | mpv's `hwdec` | `gpu-hwdec-interop` |
| --- | --- | --- |
| `vaapi` (the Linux default on Intel and AMD; shown as "VAAPI") | `vaapi,vaapi-copy` | `vaapi` |
| empty, `auto`, `auto-safe` ("Auto Safe") | `auto-safe` | `vaapi` |
| `no` ("Software (CPU)") | `no` | `no` |
| `nvdec`, `vulkan` and their `-copy` forms | `nvdec-copy`, `vulkan-copy` | `no` |
| anything else | `inbuilt_hwdec_option(hwdec)` | `no` |

- A missing interop device moves mpv on to the next list entry (`vd_lavc.c:548-551` at 0.37), so `vaapi,vaapi-copy` falls back to copy-back.
- **`vaapi-device`** is set to the chosen node, so copy-back decodes on the same GPU. If mpv can't open a DRM display, it may still fall back to X11 for copy-back.
- **Hybrid laptops** keep their default `nvdec` (`models.rs:1590`). The NVIDIA card decodes, the frame is copied, and the Intel or AMD GL context renders it. Making VAAPI the hybrid default is a question for the user.

**Scalers:** `GL_SCALER_OPTIONS`, derived from the reporter's zero-drop run: `cscale=bilinear`, `dscale=bilinear`, `correct-downscaling=no`, `linear-downscaling=no`, `scale=spline36`, `sigmoid-upscaling=yes`.

**Tone mapping:** `tone-mapping=bt.2390` and `hdr-compute-peak=no`, always on the GL path. Bilinear `dscale` aliases at ratios far from 2:1 (small windows, PiP), and the reporter's numbers decide whether it stays.

**The scaler test switch:** `CRUSTYFIN_GL_SCALERS=mpv` swaps **only** the scaler options for mpv's defaults. Tone mapping and `hdr-compute-peak` stay as above, so A and A2 differ only in scalers. It takes only the fixed values `light` (the default) and `mpv`.

**API 2.5 only:** `vd-lavc-dr=no`, alongside the fence stub (see the fence-leak section).

**Unchanged:** `gamut-mapping-mode`, the `target-*` options, `background` and `fbo-format`.

### Failures during playback

**Log messages:** GL sessions call `mpv_request_log_messages("error")`, but only when audio passthrough is off. Passthrough already asks for `v`, which includes errors, and a second call would replace that level and drop the buffer (`client.c:1888-1897`). Client log buffers ignore `msg-level` (`common/msg.c:151-157`).

**The matcher** is a pure function with unit tests, like `detects_spdif_pcm_fallback_log_message`. Log text is never shown or forwarded, because it can contain stream URLs.
- **First, the overflow notice:** a message with the prefix `overflow` ("log message buffer overflow: N messages skipped", fatal level, `msg.c:1097-1104`) is logged as a warning. This check comes before the prefix filter below, which would drop it.
- **Then the filter:** it considers only messages with `log_level <= MPV_LOG_LEVEL_ERROR` and a prefix of `libmpv_render` or `libmpv_render/…`. These prefixes are stable from 0.36 to 0.42 (`vo_libmpv.c:172`, `:176`; `hwdec.c:96`).
- **Switch to copy-back** (while zero-copy VAAPI is in use):

  | Prefix | Text | Level | Where |
  | --- | --- | --- | --- |
  | `libmpv_render` | `Mapping hardware decoded surface failed.` | fatal | `video.c:3743`, on every map failure |
  | `libmpv_render/vaapi` | `mapping VAAPI EGL image failed` | fatal | `hwdec_vaapi.c:374` |
  | `libmpv_render/vaapi` | `unsupported VA image format` | fatal | `:286` |
  | `libmpv_render` | `Initializing texture for hardware decoding failed.` | error | `video.c:957` |

  0.37 has the same texts (`hwdec_vaapi.c:256`, `:344`, `video.c:896`).
- **Fatal:** `shader compile log (status=0)` and `shader link log (status=0)`, prefix `libmpv_render` (`ra_gl.c:759-768`, `:799-803`, error level only when the status is 0). A failed shader paints blue frames while render still returns 0 (`video.c:3517-3523`).
- **The switch happens at most once per session, and so does the fatal path.** Map failures log on every frame, so later matches are counted, not acted on again.
- **Overflow:** a compile failure dumps the shader source first, one event per line (`ra_gl.c:763`). On overflow the 1,000-entry buffer drops the **oldest** entry (`msg.c:474-477`), so the status line, which comes last, survives.

**The switch to copy-back:**
1. The control thread sets `hwdec` to `vaapi-copy`. If that fails, the fatal path runs.
2. **It waits for a real decoder value.** It reads `hwdec-current` on every loop iteration (at most 0.25 s apart), whatever `stats_enabled` says, until the value is non-empty and isn't `vaapi`, for example `vaapi-copy` or `no`.
   - From 0.40 on, the value is unavailable until the first frame after the restart: `reinit` clears `hwdec_notified` (`vd_lavc.c:688`, `:1323-1330`, `:1362-1366`). On 0.37 there's no such gate (`:1355-1358`), so the value changes straight after the set.
   - If 5 seconds pass without a real value, the fatal path runs.
3. **It ignores late map failures.** The four copy-back texts in the table above are ignored from the switch until 2 seconds after that value appears.
   - mpv hands over log messages only after queued events and property changes (`client.c:935-947`), so a failure logged before the switch can arrive after it.
   - One failed map logs twice: once from the mapper (`hwdec_vaapi.c:374`), then the generic line (`video.c:3743`).
4. **It needs continuing map failures.** After that window, three more of those texts in the session run the fatal path.

**The shader lines are never ignored or counted.** They stay fatal at once, also during the window. A failed shader is cached and logs only once (`shader_cache.c:961-968`), while its frames stay blue.

**The switch check is a small pure state machine,** like the matcher, with unit tests for its timing rules:
- **Inputs:** matcher results, `hwdec-current` reads and elapsed time.
- **Output:** nothing, switch, or fatal.

Neither CI nor the reporter can make a map fail, so these tests are its only coverage.

Changing `hwdec` reinitialises the decoder and seeks exactly (`command.c:7861-7869`), so playback hitches briefly. A few blue frames may show before the event is handled, and the next session tries zero-copy again. Both are accepted for now.

**Renderer failures, counted on the render thread:**
- **Immediately fatal:**
  - `GL_CONTEXT_LOST`,
  - a non-zero reset status.

  (`eglMakeCurrent` runs only at setup and in `Drop`, so it plays no part here.)
- **Fatal after three frames in a row:**
  - render < 0,
  - an incomplete FBO after a resize,
  - a read-back error,
  - `GL_OUT_OF_MEMORY`.

**The fatal path, in every case:**
- **Flags:** the session's `renderer_failed` and the process flag are set, so the next start uses `sw`.
- **Who detects it:**
  - **The render thread:** it sets the flags and calls `mpv_wakeup`, which is safe from a render thread (`client.h:1731`). It then **parks**: it stops rendering and waits for `stop_flag`. The `GlSession` stays alive until teardown, so the video chain isn't killed.
    - Without `ADVANCED_CONTROL`, only `flip_page` waits on the render thread, and it gives up after 200 ms per frame (`vo_libmpv.c:504-516`).
    - The held pause means no new frames come.
  - **The control thread** (the log matcher or the switch check): it sets the flags. The render thread sees `renderer_failed` at the top of its next iteration and parks the same way.
  - **An unexpected exit,** meaning a panic or any loop exit while `stop_flag` isn't set: the `RenderExit` guard sets the flags and calls `mpv_wakeup`. Then the `GlSession` drops, which frees the render context while the file plays. That kills the video chain (`vo_libmpv.c:261-268`, `client.c:2143-2152`). With no audio track selected, `error_on_track` then ends the file with an error (`misc.c:247-266`).
- **The control thread checks `renderer_failed` at the top of every loop iteration,** before commands and events. When it first sees it:
  - It **pauses** playback.
  - Under the snapshot lock, it writes the **last confirmed position** into `position_secs`, which undoes a seek that was already in flight (below).
    - **Where it lives:** a new snapshot field, `confirmed_position_secs`.
    - **Its starting value** is the resume point, `req.start_seconds.unwrap_or(0)`, as `position_secs` is today (`inbuilt_player.rs:772`). A failure between `FILE_LOADED` and the first `time-pos` event therefore keeps the resume point.
    - **Who updates it:** only the `time-pos` observer (`:1904-1910`). An optimistic seek never sets it, and an unavailable `time-pos` arrives with null data and is skipped (`:1900`).
    - **It's always available.** Asking mpv for `time-pos` instead could fail: after an unexpected exit on a video-only file, `error_on_track` ends the file, and `time-pos` becomes unavailable (`command.c:834-835`).
  - It sets `snapshot.error` to "The GPU renderer stopped working. Start the video again to play it with the software renderer."
  - It sets `snapshot.buffering = false`.
- **From then on, the hold:**
  - These are ignored: `TogglePause`, `SetPaused(false)`, `FrameStep` (a forward step unpauses while a video chain exists, `playloop.c`), `SeekAbsolute` and `SeekRelative`.
  - Volume, mute, speed, track changes, stats and `Stop` still work.
  - **An ignored seek doesn't move the reported position.**
    - Today `seek_absolute` writes `position_secs` before it sends the command (`inbuilt_player.rs:913-919`). Paused, nothing would correct it.
    - `LiveReportThrottle::tick` would then report that position to the server and the resume store (`inbuilt_player_view.rs:236-291`).
    - Media keys (`media_controls.rs:438-442`, where repeated skips add up) and the digit keys (`inbuilt_player_view.rs:6148-6151`) reach it as well as the seek bar.
    - So `InbuiltMpvPlayer` shares `renderer_failed`, and `seek_absolute` checks it and writes **under the snapshot lock**, skipping the write once it's set.
    - **A seek already in flight:** `seek_absolute` may write just before the flag is set, and the hold then drops its command. A seek-bar drag makes this likely, since every mouse move seeks (`inbuilt_player_view.rs:1994`, `:2447`). The confirmed-position write on entering the hold corrects it. Both writes take the snapshot lock, so a seek either lands before the correction or sees the flag.
    - **Between the flag and the hold:** the control thread may be inside a synchronous call, such as `audio-add` or `sub-add` (`:1869-1875`), which `mpv_wakeup` doesn't interrupt. So the window before the hold has no fixed length.
      - `close_player` reads the snapshot before shutdown (`inbuilt_player_view.rs:1519-1521`). An ignored seek past 90 % could then mark the item watched and send a final stop report (`app_state.rs:3098-3123`), and nothing would correct it.
      - **So `InbuiltMpvPlayer::snapshot()`** (`inbuilt_player.rs:883-885`), the one way the UI reads the snapshot, returns `confirmed_position_secs` as `position_secs` once `renderer_failed` is set. It decides under the same lock.
      - Every report and every close after a failure therefore sees the confirmed position, however long the control thread takes. Healthy playback reports exactly as it does today.
  - **Nothing sets `eof_reached` or `buffering` again:**
    - `END_FILE` can't replace the error or set `eof_reached`. This is a pure function, `apply_end_file(snapshot, reason, renderer_failed)`, with unit tests.
    - With `keep-open=yes` (`:1309`), the end of a file also arrives through the `eof-reached` observer (`:1993-1999`), which closes the main view or plays the next episode (`inbuilt_player_view.rs:539-547`) and closes PiP (`:4843`).
    - The `eof-reached` and `paused-for-cache` (`:1937-1942`) observers therefore check `renderer_failed` too.
  - libmpv's `idle=yes` (`etc/builtin.conf:21-23`) keeps the core alive after an error end, so the session stays alive (`is_stopped()` false) and the error stays on screen. PiP closes when the session stops (`inbuilt_player_view.rs:4827`).
- **PiP gains an error display in `InbuiltPipView::render`.** Only the main view draws `snap.error` today (`:2130`), and PiP's render draws only buffering (`:5330`). An error change also counts as a change in PiP's poll (`pos_changed`), and in the main view's poll (`:517-529`), which today redraws an error only every fifth tick (`:557`).
- **No automatic restart.**

### Setting and environment variables

- **Setting:** `MpvEngineSettings.gpu_renderer: bool`, true both in the serde default (`default_true`) and in `MpvEngineSettings::default()`. It travels in `InbuiltPlaybackRequest.gpu_renderer` (built at `app_state.rs:3449`).
- **Settings → MPV Engine & Hardware,** Linux and built-in mode only: the row **Video renderer**, with the pills **GPU (OpenGL)** and **Software**, and the line "GPU tone-maps HDR and uses less CPU. Software works everywhere, and always draws with Software (CPU) decoding." Strings go in `crates/crustyfin-core/src/i18n/fr.rs` and `pt_br.rs`.
- **Environment variables:**
  - `CRUSTYFIN_GPU_RENDERER=0|off|no|false` turns the renderer off. Only under rule 4 of the fence-leak decision does `1|on|yes|true` turn it on for API 2.5.
  - `CRUSTYFIN_GL_SCALERS=light|mpv` is described above.
  - `CRUSTYFIN_GL_FENCE_STUB=0` existed only in the test builds, up to d6f4b5f.
  - `CRUSTYFIN_GL_PRIORITY=0` leaves the context at the driver's normal priority, to compare with the low one.
  - `CRUSTYFIN_GL_PACING=0` shows frames as soon as they are drawn, to compare with the pacing.
  - `CRUSTYFIN_PLAYER_STATS=1` writes the stats panel's numbers to the terminal every 5 s, with the time between frames as they are drawn, as they are shown and as the window takes them. The line holds no title, path or address. It also says what the window does, to the nearest 5 ms:
    - `window refreshes`: the time between one chance to draw and the next.
    - `waits for window`: how long a shown frame waits until the window takes it.
    - `window draws`: from the start of a refresh that takes a frame until the picture is painted.
    - `window presents`: from there until the window has presented it.
  - All of them are parsed in pure functions.

### What the session reports

- **Refresh:** stats refresh on an elapsed-time deadline. Today `stats_poll_counter` (`inbuilt_player.rs:1835`, `:1855`) can stall.
- **Unavailable counters:** shown as `—`, not "0 frames" (`inbuilt_player_view.rs:4548`).
- **Renderer fields,** kept apart from `refresh_stream_stats`, which replaces the whole struct:
  - renderer and GL renderer string,
  - output size,
  - frames rendered, published, replaced before display, and taken,
  - **per-frame render + read-back time:** average over 2 s, and maximum since the overlay was opened,
  - separate render and read-back averages, while the overlay's `glFinish` split is active,
  - whether the fence stub is active.
- **Already there:** `hwdec-current`, `frame-drop-count` and `decoder-frame-drop-count`.
- **Logs:** one `info` line, "Video renderer: OpenGL on /dev/dri/renderD128 (Mesa Intel(R) UHD Graphics 630)", plus "mpv 0.40/0.41 fence workaround on" when it applies, and a warning with the reason on any fallback. The default filter (`main.rs:66-70`) prints `info`, so `RUST_LOG` stays unset.
- **Thread names:** `cf-mpv-control` and `cf-mpv-render` (Linux's `comm` holds 15 characters).

### Files touched

| File | Change |
| --- | --- |
| `src/backend/gl_offscreen.rs` (new, Linux) | EGL/GL loading, display cache, `GlSession`, FBO, read-back, software check, robustness, fence stub |
| `src/backend/inbuilt_player.rs` | handshake and render-thread ownership, `RenderExit`, GL options and mapping, log matcher, switch check, fatal path and hold, `apply_end_file`, stats, thread names |
| `src/backend/mod.rs` | the new module |
| `src/platform/hwdec.rs` | `gl_render_node()` |
| `crates/crustyfin-core/src/models.rs` | `gpu_renderer` |
| `crates/crustyfin-core/src/i18n/fr.rs`, `pt_br.rs` | the new strings |
| `src/ui/app_state.rs` | carry the setting into the request |
| `src/ui/modals/settings_modal.rs` | the Linux row |
| `src/ui/components/inbuilt_player_view.rs` | stats lines and `—`, the PiP error display |
| `.github/workflows/ci.yml`, `release.yml` | Mesa packages and the GL tests |
| `README.md` (Linux) and `CHANGELOG.md` [Unreleased] | the new renderer, the mpv 0.40/0.41 workaround, #19 |

## Tests

**Unit tests:**
- `inbuilt_hwdec_option_for_gl`, with representative cases only, no exhaustive list of unsupported strings.
- The environment variables.
- `gpu_renderer` true in serde and in `Default`.
- `gl_render_node` on a temporary tree: sorted, NVIDIA skipped, unreadable vendor skipped.
- The software-renderer name check.
- The log matcher: prefixes, levels, texts, the overflow notice.
- The switch check:
  - waiting for a real value, including the empty and `vaapi` reads;
  - the 5-second limit;
  - map failures ignored inside the 2-second window and counted after it;
  - a shader line fatal at once, even inside the window.
- `apply_end_file`: an error after `renderer_failed` keeps the renderer message, and EOF doesn't set `eof_reached`.
- The API gates: 2.1 for the GL path, 2.5 exactly for the fence stub and `vd-lavc-dr=no`, 2.7 for `RENDERER`.

**Linux libmpv tests** (`CRUSTYFIN_TEST_LIBMPV`, Mesa llvmpipe in CI through the test parameter):
- They live beside today's libmpv tests in `inbuilt_player.rs` (`:2417` on), use the real `InbuiltMpvPlayer`, and play from a local HTTP server.
- Each failure injection uses its own flag.
- **Each GL test resets the process-wide failure flag first,** through a `#[cfg(test)]` helper, so one test's fatal path can't send the next one to `sw`.

| Test | What it checks |
| --- | --- |
| `gl_renderer_shows_the_test_pattern` | Saturated quadrants (red, green, blue, white). Asserts the GL renderer is in use. Checks each quadrant's BGRA values and opaque alpha. Then pauses, resizes, and checks the new size and the quadrants again. |
| `gl_failure_after_context_creation_uses_sw` | Fails the test render after the mpv render context exists. The hook records that it ran, so an earlier, unrelated fallback can't pass the test. Playback goes through `sw` on the same core. |
| `gl_failure_mid_session_pauses_with_error` | Fails rendering after N frames. Asserts that playback pauses and stays paused through `TogglePause`, `SetPaused(false)`, `FrameStep(true)` and `seek_absolute`; that `position_secs` is unchanged after the ignored seek; that `snapshot.error` is set and `buffering` is false; that the process flag is set; and that shutdown finishes. |
| `overlapping_gl_sessions` | Starts B before A's teardown ends. B keeps rendering after A is gone. |
| `gl_renderer_tone_maps_pq` | Lowest priority. Cut it if it proves version-dependent. Drives libmpv directly with `vf=format=gamma=pq:primaries=bt.2020`: an SDR patch and PQ patches at about 200 and 4,000 nits, compared on averages with tolerances. The control run uses `tone-mapping=clip` on GL. |

**CI:** the Linux jobs install `libmpv2 libegl1 libegl-mesa0 libgl1-mesa-dri`.
- The GL tests run with `--test-threads=1 --nocapture`.
- The step greps for `GL renderer: llvmpipe` and `test result: ok. N passed`.
- `release.yml` runs only the pattern test, so a slow llvmpipe run can't block a release.
- The runner has no render node, so Mesa lists only its software device there.
- CI covers mpv 0.37. The reporter covers 0.40, and with it the fence stub.
- `ci.yml` runs on this branch only through `workflow_dispatch`, after a push, which needs the user's OK.

The Windows build and tests run locally; the Linux code is built and tested only in CI.

## Test build for the reporter (only after the user's OK)

- **Build:** CI artifacts only (tarball and AppImage), no release or tag.
- **Setup:** the same title and machine. Settings → MPV Engine & Hardware → Hardware video decoding: **VAAPI** (their default), unless stated otherwise.

| | Renderer | Decoding | Length | Purpose |
| --- | --- | --- | --- | --- |
| A | GPU (default; the fence workaround is on) | VAAPI | 20 min | the new default; `hwdec-current` must read `vaapi`, not `vaapi-copy` |
| A2 | GPU, `CRUSTYFIN_GL_SCALERS=mpv` | VAAPI | 1 min | scalers only |
| B | GPU | Software (CPU) | 1 min | |
| C | Software (`CRUSTYFIN_GPU_RENDERER=0`) | VAAPI | 20 min | 1.0.0's path on the same build, and the memory baseline |
| L (optional) | as A, with `CRUSTYFIN_GL_FENCE_STUB=0` | VAAPI | 20 min | the fence leak itself |

**For all runs, in the first minute:**
- Open the stats overlay once playback is steady (about 10 s in), then read it at 20 s and again at 60 s. Read:
  - renderer and GL renderer string,
  - output size,
  - `hwdec-current`,
  - dropped frames (mpv and decoder),
  - frames replaced before display,
  - per-frame render + read-back time (average and maximum), and the separate averages.
- Jiffies from `/proc/<pid>/task/*/stat` over the same window, with names from `comm`. A thread waiting on the GPU uses no jiffies, which is why the overlay times are there.

**For A, C and L,** with nothing else running:
- **Warm-up:** play any video for a few seconds and close it.
- Then, before playback, and again after closing the video: `ls /proc/<pid>/fd | wc -l`.
- At 0, 10 and 20 minutes, run the sampling script from the instructions. It takes 11 samples one second apart and prints the medians of:
  - `ls /proc/<pid>/fd | wc -l`,
  - `VmRSS` from `/proc/<pid>/status`,
  - `Slab`, `SReclaimable` and `SUnreclaim` from `/proc/meminfo`.
- About 5 seconds into each sampling window, note "frames rendered" from the stats overlay.

**For all of them:**
- **Logs:** run from a terminal with `RUST_LOG` unset, and copy the "Video renderer:" line and any warnings.
- **HDR:** in a bright scene, are highlights clipped or rolled off?
- **A/V sync:** does it feel right?

**Success:**
- **A:** `hwdec-current` reads `vaapi`, no drops in steady playback, highlights roll off, and the maximum per-frame time stays well under 41 ms (24p). CPU well under 1 core is a target, not the main criterion.
- **Scalers:** decided by comparing A with A2.
- **PBOs:** only if read-back is a large share of the per-frame time while frames drop.
- **A, C and L over 20 minutes:** the decision rule in the fence-leak section.

## Out of scope

- NVIDIA rendering, output above 1080p and shared Vulkan textures.
- gpu-next, GLES and surfaceless.
- macOS and the Windows `d3d11` path.
- A render-quality setting and automatic restart.
- PBOs, until the numbers ask for them.
- HDR output.
- A/V timing from `NEXT_FRAME_INFO` for `sw` and `d3d11`: a follow-up. The GL path has it.
- The hybrid default: a question for the user.
- A three-way renderer setting, needed only if rule 4 of the fence-leak decision applies.

## What changed since round 7

| Finding (who) | Change |
| --- | --- |
| The confirmed position had no starting value, so a failure before the first `time-pos` event could reset a resumed video to 0 (Helium, Astra; Fable as a note) | `confirmed_position_secs` starts at the resume point, `req.start_seconds.unwrap_or(0)`. |
| The window before the hold isn't bounded: `mpv_wakeup` doesn't interrupt synchronous calls, and a close in it can mark an item watched (Astra; Fable confirmed the timing) | `snapshot()` returns the confirmed position once `renderer_failed` is set, under the snapshot lock. Healthy playback is unchanged. This replaces the round 6 "accepted" note. |

## What changed since round 6

| Finding (who) | Change |
| --- | --- |
| Abandoning also fired when no mpv render context existed, so an ordinary setup failure became an error and a leak (Fable) | Abandon only when the mpv render context exists. Otherwise `Drop` destroys the EGL context and setup takes the normal `sw` fallback. |
| `time-pos` can be unavailable when the hold starts, after an error end of a video-only file (Helium, Astra) | The hold writes the last confirmed position, kept from the `time-pos` observer. |
| Reporting can read an optimistic position before the hold corrects it (Astra) | Accepted and stated: a window of milliseconds, corrected by the next report. Confirmed-position reporting for all playback is out of scope. (Round 7 replaced this: `snapshot()` returns the confirmed position after a failure.) |
| The sampling script can't read the overlay's frame count (Helium, Astra) | The script takes medians of the `/proc` counters only. The reporter notes the frame count by hand, about 5 seconds into each window. |

## What changed since round 5

| Finding (who) | Change |
| --- | --- |
| The 2-second window and three-hit count also swallowed shader failures (all three) | They apply only to the four map-failure texts. Shader lines stay fatal at once; a failed shader is cached and logs once (`shader_cache.c:961-968`). |
| Abandoning a session during setup would still try the `sw` fallback on the same core (Helium, Astra) | The setup error path stops there: process flag, renderer error, abandoned teardown. |
| An abandoned core runs code from a library that could be unloaded (Astra) | A clone of the `Arc<LibMpvApi>` is leaked with the handle and fd. |
| The abandoned `Drop` still made mpv and EGL calls without our context (Helium, Fable) | In that case `Drop` calls nothing: it leaks the callback `Arc`, the render context and the EGL context. |
| A seek in flight when the flag is set still moves the position (Fable, Helium) | On entering the hold, the control thread writes `time-pos` under the snapshot lock, and `seek_absolute` checks and writes under the same lock. |
| One frame (7.9 MiB) is bigger than the 7 MiB bound (Astra) | Medians of 11 samples at each point, with a script for the reporter. A failing A is repeated before anything changes. |
| Fd check after closing was exact; rule 4's scope; rule 3's metric (Fable) | Within 5 of the warm baseline. Rule 4: repeat, look at the cause, and the API 2.5 gate is only the interim default. Rule 3 uses `VmRSS + SUnreclaim`. |
| "Unavailable while restarting" holds only from 0.40 (Fable) | Stated per version. |
| The switch check has no coverage (Fable) | A pure state machine with unit tests. |
| The main view redraws every fifth tick, not sixth (Helium) | Corrected. |

## What changed since round 4

| Finding (who) | Change |
| --- | --- |
| An ignored seek still moves the reported position (Fable, Astra, Helium) | `seek_absolute` skips its early `position_secs` write once `renderer_failed` is set. The fatal-path test asserts the position is unchanged. |
| The `eof-reached` observer is a second writer of `eof_reached`; `paused-for-cache` sets `buffering` (all three) | Both observers check `renderer_failed`. |
| The switch check can turn a successful recovery into a fatal (Astra) | Wait for a real decoder value, ignore matcher hits for 2 s after it, then require three more. |
| The overflow notice would be filtered out, and the buffer drops the oldest entry (Astra, Helium) | Checked before the prefix filter. Text corrected. |
| Direct rendering can't happen here; PBO buffers aren't fenced (Fable, Astra) | DR needs `ADVANCED_CONTROL`, which CrustyFin never passes. The PBO pool is `host_mutable`. The AMD copy claim is removed. `vd-lavc-dr=no` stays as a guard, with a comment on `ADVANCED_CONTROL`. |
| A's memory threshold is inside noise; the fd baseline misses the cached EGL display's fd; per-run normalisation (Fable, Astra) | C runs 20 minutes as the baseline. A fails only if its `VmRSS + SUnreclaim` growth exceeds C's by 7 MiB per 10 minutes (128 MiB over 3 hours, scaled by time). Warm-up before the fd baseline. L is optional, normalised by its own frames. A doubles as the old L2. |
| Rule 3's consequence was large (Fable) | Under the new rule 4, the renderer is off on API 2.5 with an environment-variable opt-in. The three-way setting moves to a follow-up. |
| Freeing after a failed rebind is undefined behaviour (Astra; Fable and Helium accepted freeing) | The unreachable case abandons the session: no free, no core destroy, the handle and fd leak, an idle core remains. |
| `eglMakeCurrent` can't detect a reset during playback (Fable) | Removed from the fatal list. |
| The main view's poll ignores error changes (Helium) | It counts them, like PiP's. |

## What changed since round 3

| Finding (who) | Change |
| --- | --- |
| `END_FILE` overwrites the renderer error after an unexpected exit kills the video chain (Fable, Astra) | `apply_end_file` keeps the error and ignores EOF once `renderer_failed` is set. `idle=yes` keeps the session alive. |
| The hold misses `FrameStep`; seeks undecided (Fable, Astra, Helium) | `FrameStep` and both seeks are ignored too. Volume, mute, speed, tracks, stats and `Stop` still work. |
| What the counted-fatal path does to the render thread (Fable) | It parks. The `GlSession` lives until teardown, so the video chain isn't killed. |
| `RenderExit` order and arming (Fable, Astra, Helium) | Created after `Ok` is sent, declared after the `GlSession`, so it drops first. |
| `renderer_failed` checked late (Helium) | Checked at the top of every control and render loop iteration. |
| `buffering` left on with the error (Helium) | Set to false. |
| Fence leak: no rule, wrong counters, no bound (Fable, Astra, Helium) | Per-session bound stated. A `glFenceSync` stub returning NULL, on API 2.5 only. Runs L (stub off) and L2 (stub on) with fds, `VmRSS`, three slab counters and frames, 10→20 min slope, numeric rule. A three-way setting only if L2 fails. |
| Stub as fallback (Fable) versus opt-in (Astra) | The stub is the default on API 2.5. Fable's own check of its side effects holds, and Helium's point stands: Intel can't vouch for AMD. **New in this round:** direct rendering also polls fences (`video.c:1055-1066`), is on for AMD (`common.c:51-60`), and the stub would break it. So the stub comes with `vd-lavc-dr=no`. (Round 4 corrected this: DR can't happen without `ADVANCED_CONTROL`.) |
| Matcher details (Fable, Helium) | Prefixes `libmpv_render` and `libmpv_render/…`, `log_level <= error`, the generic `Mapping hardware decoded surface failed.`, acts once, overflow notice logged. |
| The switch's check rides on stats polling; pre-switch errors count (Helium, Astra) | `hwdec-current` read every iteration for up to 5 s, whatever `stats_enabled` says. Earlier mapper messages are ignored until it changes. |
| `vaapi` interop rejected leaves `auto` (Fable, Astra) | Set `no`. |
| Robustness attribute for desktop GL (Astra, Fable) | EGL 1.5 or `KHR_create_context` attributes, retry without, `glGetGraphicsResetStatus` each frame. The hang-recovery trade is stated. |
| `Drop` details (Helium, Astra) | Identity check before any rebind; GL object deletion only when current; null guards. |
| Free without a current context (Astra: keep it current or leak the core; Fable: free and note it) | The context stays current from setup to `Drop`, and a lost one stays current, so the free runs on our context. The unreachable not-current case still frees: leaking the core is worse. Stated in the code comment. |
| Bounded drains (Fable) | At most 16 reads. `GL_CONTEXT_LOST` is fatal at once. |
| Pre-init parity (Helium, Fable) | Step 0: today's pre-init block stays. |
| Process flag in tests (Astra) | Reset by a `#[cfg(test)]` helper at the start of each GL test. |
| L: frames, fds after close, iris isn't radeonsi (Helium) | Added to L and L2. |
| Citations (Helium) | `vo_libmpv.c:120-127` and `:230-239`. |

## What changed since round 2

| Finding (who) | Change |
| --- | --- |
| `EGL_EXT_device_drm_render_node` is a device extension; the software device returns a `NULL` node (Astra, Fable) | Checked per device. `NULL` means no match. |
| Software-GL names (Astra) | mpv's list (Software Rasterizer, Mesa X11, llvmpipe, softpipe) plus swrast and zink, and the check is mandatory (Fable: Mesa 24 VMs). |
| Fence leak in mpv 0.40/0.41 (Astra) | Documented, with a run for the reporter. (Round 3 replaced this.) |
| `video-timing-offset=0` makes this app's video lag (Fable) versus restoring it on fallback (Astra) | Dropped. GL matches `sw` and `d3d11`. Timing for all three is a follow-up. |
| GL options leak into the `sw` fallback (Fable) | Only `gpu-hwdec-interop` is set before the handshake. Everything else is set after `Ok`. |
| `gpu-hwdec-interop` on builds without VAAPI, and for copy-only choices (Astra) | `no` for copy-only and software decoding. (Round 3: `no` on rejection.) |
| `request_log_messages("error")` would replace passthrough's `v` (Helium) | Requested only without passthrough. |
| More broken-frame causes: mapper initialisation, shader failures (Astra) | Matcher extended. The decoder switch is verified, and persistent failure goes to fatal. |
| An unexpected render-thread exit after `Ok` reaches nobody (Fable, Astra) | A `RenderExit` guard sets flags and calls `mpv_wakeup`. |
| `Drop` when `eglMakeCurrent` fails (Fable, Helium) | It still frees. (Round 4 replaced this with abandoning the session.) |
| Callback `Arc` and fd ownership (Helium) | The `Arc` goes to the render thread, its raw pointer is made at registration and reclaimed in `Drop`. The fd is an `OwnedFd` held by the control thread. |
| PiP has no error display (Helium) | Added, and the PiP poll reacts to error changes. |
| Render and read-back can't be separated (Fable); max over 2 s windows misses frames (Astra) | `glFinish` split while the overlay is open. Combined per-frame maximum since the overlay opened. |
| Scaler run also changed HDR processing (Astra) | A2 changes only the scalers. |
| CI: software-device selection, `--nocapture`, a slow `release.yml` (Helium, Astra, Fable) | The test parameter picks `EGL_MESA_device_software`. `--test-threads=1 --nocapture`. Only the pattern test runs in `release.yml`. |
| Tests: proof the injection ran, a fatal-path test, matcher and API-gate units, merge resize, PQ lowest value (Astra, Fable) | All applied. PQ marked cuttable. |
| Smaller points (all) | Drain GL errors after create and before each render. `get_proc_address` wrapper. `GL_PIXEL_PACK_BUFFER` 0. The clamp uses `Sw \| Gl(_)` at `:1580`. No handshake timeout, stated as a known risk. Real decoder names in the reporter steps. The `vaapi-device` X11 caveat. Mesa line citations corrected. |

## What changed since round 1

| Finding | Change |
| --- | --- |
| `hwdec-interop` is unavailable before `loadfile` | `vaapi,vaapi-copy`, and the GL path needs API ≥ 2.1. |
| The surfaceless fallback could land on software or the wrong GPU | Device platform only, matched by render node. |
| Render-node choice | `gl_render_node()`: sorted, vendor checked, opened before it's chosen. |
| `RENDERER` | Sent only on API ≥ 2.7. |
| Thread ownership | One owner, a handshake before `loadfile`, a `Drop` guard. |
| Broken frames | The log matcher above. |
| FBO 0 bound after mpv's clear | Rebind before read-back, pack state each frame, completeness checks, a sentinel colour. |
| CUDA interop wakes NVIDIA | `gpu-hwdec-interop=vaapi`. |
| Copy-back on the wrong GPU | `vaapi-device`. |
| Hybrid default | Kept. A question for the user. |
| Stats | Time-based refresh, `—`, separate fields, timings. |
| `RUST_LOG` | Left unset. |
| Tests | Rebuilt as above. |
| Plan text corrections | Applied. |
