// In-page PiP works on the TV's plain HTTP origin and keeps JPEG previews on the same page.
export function clampPosition(x, y, width, height, viewport) {
  const left = viewport.left + 8;
  const top = viewport.top + 8;
  return {
    x: Math.max(left, Math.min(x, viewport.left + viewport.width - width - 8)),
    y: Math.max(top, Math.min(y, viewport.top + viewport.height - height - 8)),
  };
}

export function pictureInPicture({ panel, handle, size, close, onClose }) {
  let position;
  let drag;
  let frame;
  const viewport = () => ({
    left: window.visualViewport?.offsetLeft ?? 0,
    top: window.visualViewport?.offsetTop ?? 0,
    width: window.visualViewport?.width ?? innerWidth,
    height: window.visualViewport?.height ?? innerHeight,
  });
  const place = () => {
    if (panel.hidden) return;
    const view = viewport();
    panel.style.setProperty(
      '--pip-limit',
      `${Math.max(120, Math.min(view.width - 16, ((view.height - 72) * 16) / 9))}px`,
    );
    const rect = panel.getBoundingClientRect();
    position = clampPosition(
      position?.x ?? view.left + view.width - rect.width - 16,
      position?.y ?? view.top + view.height - rect.height - 16,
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
    if (!event.isPrimary || event.button !== 0) return;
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
    if (!['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown', 'Home'].includes(event.key)) return;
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
    sync() {
      if (panel.hidden) finish();
      else place();
    },
  };
}
