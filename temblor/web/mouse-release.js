// SPDX-License-Identifier: GPL-2.0-or-later
// A separate click target consumes the whole recapture click, including mouse-down.
export function mouseRelease(canvas, onCapture) {
  const button = document.getElementById("recapture");
  let generation = 0;
  button.onclick = async () => {
    const attempt = ++generation;
    try {
      await canvas.requestPointerLock();
    } catch {
      return; // Keep the click target available for retry.
    }
    if (attempt !== generation) {
      if (button.hidden && !document.getElementById("menu").hidden &&
          document.pointerLockElement === canvas) document.exitPointerLock();
      return;
    }
    if (document.pointerLockElement === canvas) {
      button.hidden = true;
      onCapture?.();
    }
  };
  return {
    get released() { return !button.hidden; },
    release() {
      button.hidden = false;
      if (document.pointerLockElement === canvas) document.exitPointerLock();
    },
    reset() {
      generation++;
      button.hidden = true;
    },
  };
}
