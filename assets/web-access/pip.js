// iOS needs a playing video and a fresh user gesture to present native PiP.
// Prepare it from the existing decoded frames, without another capture or network loop.
export function iosPreview(button, onEnter, onExit) {
  const ios =
    /iPhone|iPad|iPod/.test(navigator.userAgent) ||
    (/Macintosh/.test(navigator.userAgent) && navigator.maxTouchPoints > 1);
  if (!ios || !HTMLCanvasElement.prototype.captureStream) return;
  let video;
  let context;
  let active = false;
  let failed = false;
  function reset() {
    const player = video;
    video = context = undefined;
    active = false;
    button.hidden = true;
    if (!player) return;
    try {
      if (document.pictureInPictureElement === player)
        document.exitPictureInPicture().catch(() => {});
      else if (player.webkitPresentationMode === 'picture-in-picture')
        player.webkitSetPresentationMode('inline');
    } catch {
      // WebKit can already be leaving PiP. Always tear down the media tracks.
    }
    player.pause();
    player.srcObject?.getTracks().forEach((track) => track.stop());
    player.srcObject = null;
    player.remove();
  }
  function fallback(player) {
    if (video !== player) return;
    failed = true;
    const wasActive = active;
    reset();
    if (wasActive) onExit();
  }
  function prepare() {
    const player = document.createElement('video');
    video = player;
    const standard = document.pictureInPictureEnabled && player.requestPictureInPicture;
    if (!standard && !player.webkitSetPresentationMode) return fallback(player);
    const canvas = document.createElement('canvas');
    canvas.width = 1024;
    canvas.height = 576;
    context = canvas.getContext('2d');
    if (!context) return fallback(player);
    player.muted = true;
    player.playsInline = true;
    player.className = 'pip-source';
    player.setAttribute('aria-hidden', 'true');
    document.body.append(player);
    player.srcObject = canvas.captureStream();
    const changed = () => {
      if (video !== player) return;
      const presented =
        document.pictureInPictureElement === player ||
        player.webkitPresentationMode === 'picture-in-picture';
      if (active === presented) return;
      active = presented;
      if (active) onEnter();
      else onExit();
    };
    player.addEventListener('enterpictureinpicture', changed);
    player.addEventListener('leavepictureinpicture', changed);
    player.addEventListener('webkitpresentationmodechanged', changed);
    player.addEventListener('error', () => fallback(player));
    player
      .play()
      .then(() => {
        if (video !== player) return;
        if (!standard && !player.webkitSupportsPresentationMode?.('picture-in-picture'))
          return fallback(player);
        button.hidden = false;
      })
      .catch(() => fallback(player));
  }
  button.addEventListener('click', async () => {
    const player = video;
    if (!player || active) return;
    try {
      if (document.pictureInPictureEnabled && player.requestPictureInPicture)
        await player.requestPictureInPicture();
      else player.webkitSetPresentationMode('picture-in-picture');
    } catch {
      fallback(player);
    }
  });
  return {
    get active() {
      return active;
    },
    frame(image) {
      if (failed) return;
      try {
        if (!video) prepare();
        context?.drawImage(image, 0, 0, context.canvas.width, context.canvas.height);
      } catch {
        fallback(video);
      }
    },
    reset,
  };
}

// In-page PiP works on the TV's plain HTTP origin and keeps JPEG previews on the same page.
export function clampPosition(x, y, width, height, viewport) {
  const left = viewport.left + 8;
  const top = viewport.top + 8;
  return {
    x: Math.max(left, Math.min(x, viewport.left + viewport.width - width - 8)),
    y: Math.max(top, Math.min(y, viewport.top + viewport.height - height - 8)),
  };
}

export function pictureInPicture({ panel, handle, size, close, onClose, toolbar }) {
  let position;
  let docked = false;
  let drag;
  let frame;
  const viewport = () => ({
    left: window.visualViewport?.offsetLeft ?? 0,
    top: window.visualViewport?.offsetTop ?? 0,
    width: window.visualViewport?.width ?? innerWidth,
    height: window.visualViewport?.height ?? innerHeight,
  });
  const place = () => {
    if (docked || panel.hidden) return;
    const view = viewport();
    panel.style.setProperty(
      '--pip-limit',
      `${Math.max(120, Math.min(view.width - 16, ((view.height - 60) * 16) / 9))}px`,
    );
    const rect = panel.getBoundingClientRect();
    // Keep the thumb controls clear on portrait phones.
    const startY =
      toolbar && view.width < 900 && view.height > view.width
        ? toolbar.getBoundingClientRect().bottom + 8
        : view.top + view.height - rect.height - 16;
    position = clampPosition(
      position?.x ?? view.left + view.width - rect.width - 16,
      position?.y ?? startY,
      rect.width,
      rect.height,
      view,
    );
    panel.style.left = `${position.x}px`;
    panel.style.top = `${position.y}px`;
  };
  const schedule = () => {
    cancelAnimationFrame(frame);
    frame = requestAnimationFrame(place);
  };
  const finish = () => {
    if (drag && handle.hasPointerCapture?.(drag.id)) handle.releasePointerCapture(drag.id);
    drag = undefined;
    panel.classList.remove('dragging');
  };
  handle.addEventListener('pointerdown', (event) => {
    if (docked || !event.isPrimary || event.button !== 0) return;
    place();
    drag = { id: event.pointerId, x: event.clientX, y: event.clientY, start: { ...position } };
    handle.setPointerCapture(event.pointerId);
    panel.classList.add('dragging');
  });
  handle.addEventListener('pointermove', (event) => {
    if (!drag || drag.id !== event.pointerId) return;
    position = {
      x: drag.start.x + event.clientX - drag.x,
      y: drag.start.y + event.clientY - drag.y,
    };
    schedule();
  });
  for (const type of ['pointerup', 'pointercancel', 'lostpointercapture'])
    handle.addEventListener(type, finish);
  handle.addEventListener('keydown', (event) => {
    if (docked || !['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown', 'Home'].includes(event.key))
      return;
    event.preventDefault();
    event.stopPropagation();
    place();
    const step = event.shiftKey ? 40 : 10;
    if (event.key === 'Home') position = undefined;
    else {
      position.x += event.key === 'ArrowLeft' ? -step : event.key === 'ArrowRight' ? step : 0;
      position.y += event.key === 'ArrowUp' ? -step : event.key === 'ArrowDown' ? step : 0;
    }
    place();
  });
  size.addEventListener('click', () => {
    const expanded = panel.classList.toggle('expanded');
    size.setAttribute('aria-pressed', String(expanded));
    place();
  });
  close.addEventListener('click', onClose);
  panel.addEventListener('keydown', (event) => {
    if (event.key !== 'Escape') return;
    event.preventDefault();
    event.stopPropagation();
    onClose();
  });
  window.addEventListener('resize', schedule);
  window.visualViewport?.addEventListener('resize', schedule);
  window.visualViewport?.addEventListener('scroll', schedule);
  return {
    sync(inline = false) {
      docked = inline;
      if (docked || panel.hidden) finish();
      else place();
    },
  };
}
