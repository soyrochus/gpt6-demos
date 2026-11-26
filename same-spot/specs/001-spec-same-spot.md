# Same Spot

**001 · Product and technical specification · Android v1 · Draft for implementation**

Same Spot helps someone take a new photograph from the viewpoint of an earlier one. The photographer chooses a reference, looks through it at the live scene, and moves until the landmarks line up. After capture, a thumb swipe reveals what changed. A pair of photographs of a family at the same kitchen table should work just as well as two views of a Valencia street.

The central promise is **framing continuity**. A window ledge that sits under the reference ledge at the shutter should still sit there in the saved comparison. The photographer controls viewpoint and timing. The app controls crop, orientation, and how the two images are displayed and exported.

## The first minute

| Choose | Align | Compare |
| --- | --- | --- |
| [![Start screen with a reference photograph and two entry points](../mockup/01-start.png)](../mockup/01-start.png) | [![Live camera with a translucent reference, opacity slider, and shutter](../mockup/02-align.png)](../mockup/02-align.png) | [![Then and Now wipe with Retake and Share pair actions](../mockup/03-compare.png)](../mockup/03-compare.png) |

The mockups establish the hierarchy, labels, palette, and gestures. Their independently generated Valencia street views illustrate the screens. For the running app, both images in a sample pair must depict the same scene from the same viewpoint. Image bounds at runtime follow the reference photograph’s proportions.

### Choose a reference

On first launch, show **Choose a photo** and **Try the sample**. Choosing a photo opens Android’s single-image photo picker. On cancellation, return to Start. On selection, read the image, apply its EXIF orientation (including reflection), and keep an app-private copy for the session. If the provider cannot supply the file or the decoder cannot read it, show “Couldn’t open this photo” and offer the picker again. An existing session survives a failed import.

**Try the sample** opens Compare with a bundled, aligned pair so a visitor anywhere can try the wipe offline, before granting camera access. Use **Use this reference** in place of **Retake** for the sample. It opens Align with the sample’s first photograph. The sample must be cleared for redistribution. An Edificio Europa pair would make a suitable field demonstration once a matching second photograph and publication rights are available.

### Align and take the shot

Request camera permission when the photographer first enters Align. Show the rear camera through a frame with the reference image’s proportions. Lay the entire reference over it at **50% opacity**. Moving the phone changes the viewpoint. The **Reference opacity** slider runs from 0% (live camera only) to 100% (reference only). Changing opacity leaves the camera framing and the captured pixels untouched.

Place the shutter outside the photograph. Enable it when the preview and capture use cases are bound to the current frame. One press takes one still. While capture is pending, disable repeat presses and announce progress. A successful capture opens Compare at the midpoint. On failure, keep the reference and opacity in Align, explain the error, and re-enable the shutter when the camera is ready. Back returns to the previous screen.

If permission is denied, keep the selected reference. Offer a return to Start and a retry when Android allows another request. When permission must be enabled in Settings, provide that action and recheck on return. If the rear camera is absent or busy, keep the sample comparison available and explain how to retry.

### Compare, retake, and share

Draw **Then** on the left and **Now** on the right inside a single frame. Drag the vertical divider to reveal either whole image. Both layers stay fixed as the divider moves. Keep original colors on both sides. The monochrome reference in the mockup is a property of that photograph.

**Retake** opens Align with the same reference and last opacity. Keep the previous capture until the replacement is complete. Backing out of a retake restores the previous comparison. Back from Compare returns to Start. Offer **Resume comparison** there whenever a completed personal pair exists. Starting another personal pair replaces the previous one only after a successful new capture.

**Share pair** creates one JPEG with two equal-sized panels, the full reference frame on the left and the matching capture on the right. Set “Then” and “Now” in a narrow caption strip below the panels. The export always includes both complete frames regardless of the divider position. Open the Android Sharesheet with the JPEG. Cancelling returns to the same comparison and divider position. On export failure, retain the pair and offer retry.

## Framing contract

1. Interpret the reference in its visually upright orientation. Use its oriented width-to-height ratio for the composition frame. Fit that rectangle inside the available screen area, leaving unused space around it as needed. A wide photograph on an upright phone must show both horizontal edges.
2. Bind CameraX preview and still capture in one `UseCaseGroup` with a shared `ViewPort` matching the frame aspect and display rotation. Fill that frame with the corresponding camera crop. Keep the rear camera unmirrored. A single frame rectangle determines where Compose draws the reference, clips the preview, and handles comparison gestures.
3. Preserve CameraX’s crop and rotation when materializing the still. Apply each transform exactly once, taking the output path’s existing crop and EXIF handling into account. The saved **Now** contains the camera image alone. Store it in upright frame coordinates so Compare and export can draw each image into the same bounds without another center crop. Scale uniformly throughout.
4. When the device rotates, keep the reference orientation and the relative proportions of the frame. Recompute its screen bounds and rebind the viewport before enabling capture. In landscape, controls may move beside the image to preserve usable framing space. On Compare, keep the divider at the same fractional position after rotation.

The app can preserve a camera crop. Matching perspective across years, different lenses, or moving subjects still depends on where the photographer stands. V1 uses the default rear lens and manual alignment. Automatic registration, a location guide, and a multi-project gallery are outside this release.

## Android implementation

| Concern | Implementation |
| --- | --- |
| Build | A standalone native Android module under `same-spot/`, written in Kotlin. Use Android Studio and a checked-in Gradle wrapper with Kotlin DSL. Set the initial minimum to API 26 as a project choice. Pin stable, mutually compatible Android Gradle plugin, Kotlin, Compose, and CameraX versions when scaffolding. |
| Interface | Jetpack Compose for Start, controls, overlays, and comparison. Host CameraX `PreviewView` inside the measured composition frame. Verify overlay compositing on a physical device. |
| Camera | Bind `Preview` and `ImageCapture` to the active screen lifecycle. Release the camera when leaving Align or backgrounding the app. Restore preview on return after checking permission and viewport size. |
| Import and persistence | Use the Android photo picker contract and its system fallback. Keep full-quality source files on disk and decode bounded display copies. Store the last completed personal pair and any in-progress reference in app-private storage. Keep image bytes out of saved UI state. |
| Export | Render off the UI thread. Cap each panel’s long edge at 2048 pixels, respecting both sources’ usable resolution. Use the same panel dimensions for both. Encode fresh pixels without copying source metadata such as GPS. Share a read-only content URI with a temporary grant and keep the file available long enough for the receiving app to read it. |
| Runtime | All app processing runs on the device. Bundled and locally available images work offline. A photo provider may need a connection to retrieve an image held only in the cloud. The app needs camera permission for live capture. |

**Session recovery.** Persist the active screen, reference, opacity, completed capture identifier, and divider fraction across recreation and process death. Stage new files separately and commit the completed pair only after both images are readable. On an interrupted capture, return to a usable draft or the previous completed pair. Opening the sample leaves personal files intact. On a later cold launch, Start offers the most recent completed comparison or unfinished alignment as applicable.

**Accessible operation.** Give the shutter the accessible name “Take photo”. Expose the opacity and divider as adjustable percentage controls with increment and decrement actions, including both endpoints. Announce the opacity as the reference’s share and divider position as the percentage showing Then. Use 48 dp minimum touch targets, readable labels over both light and dark images, and layouts that reflow around system insets and increased text size. Keep Back available through Android system navigation.

Platform references: [CameraX viewport and crop](https://developer.android.com/media/camera/camerax/configuration#crop-rect), [CameraX output transformations](https://developer.android.com/media/camera/camerax/transform-output), [Android photo picker](https://developer.android.com/training/data-storage/shared/photo-picker), and [Android file sharing](https://developer.android.com/training/secure-file-sharing).

## Acceptance

| ID | Exercise | Pass condition |
| --- | --- | --- |
| A1 | On a fresh installation in airplane mode, try the sample, move the divider to both ends, and share to a local receiver. | The comparison works before camera permission is requested. The receiver can read a labelled JPEG containing both full frames. |
| A2 | Select an ordinary JPEG, a PNG, and JPEG fixtures with rotated and reflected EXIF tags. Include portrait, landscape, and square references. Cancel the picker once and try a corrupt file once. | Valid references show upright with all four edges visible. Cancellation and decode failure leave a usable entry screen and preserve any previous completed pair. |
| A3 | On a physical Android phone, fix the camera on a static flat target with four distinct marks near its corners. Take a reference from that position, reopen it, and capture again. Record the settled preview before the shutter. Repeat in portrait and landscape, including a reference with an aspect ratio different from the screen. | For each mark, its horizontal and vertical positions in the clean capture and the exported Now panel differ from the live preview by at most 1% of frame width and height respectively. Measure in normalized image coordinates, excluding UI, margins, and captions. Keep the preview, still, export, device model, and OS version with the result. |
| A4 | With a visibly different reference and live target, capture once at 0% and once at 100%. Press the shutter twice quickly. | Opacity endpoints show the expected source. Each accepted shutter action creates one clean camera still. No trace of the overlay appears in either capture. |
| A5 | Swipe the divider to 0%, 50%, and 100%, rotate, retake, cancel a retake, and then complete one. | Landmarks stay stationary as the divider moves. Rotation retains the split. Cancellation restores the earlier pair. Only a successful replacement changes Now. |
| A6 | Deny permission, return via Settings, background and resume Align, and recreate the process on Compare. Exercise a failed capture or file write. | The app recovers with the selected reference or last complete pair intact. A failed write never replaces a good capture. Camera access ends outside Align. |
| A7 | Share from both divider endpoints and cancel once. Inspect a received file made from a reference with GPS metadata. | Both exports contain the same two complete panels in Then/Now order, with upright pixels, captions, and no source GPS metadata. Cancelling keeps the comparison usable. |
| A8 | Complete the personal-photo flow with TalkBack, then use a compact landscape screen with large text. | The photographer can choose, adjust opacity, capture, reveal either whole image, and share. Controls remain reachable without covering the framing area. |

Use deterministic fixtures for crop math, EXIF normalization, wipe bounds, and export dimensions. Use the emulator for navigation and recovery. The physical-phone result in A3 is the release evidence for framing continuity.
