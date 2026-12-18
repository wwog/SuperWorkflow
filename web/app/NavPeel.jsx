import { useLayoutEffect, useRef, useSyncExternalStore } from "react";

const desktop = window.matchMedia(
  "(min-width: 651px) and (hover: hover) and (pointer: fine)",
);
function subscribe(listener) {
  desktop.addEventListener("change", listener);
  return () => desktop.removeEventListener("change", listener);
}

export function useDesktop() {
  return useSyncExternalStore(subscribe, () => desktop.matches);
}

// Keep the reflected page out of focus order, form submission and hit testing.
// Capture it only while the edge is lifted, never on every pointer move.
function reflectPage(layer) {
  const shell = layer.closest(".shell");
  const source = shell.querySelector(":scope > :is(.workList, .fullPage, main)");
  if (!source) return;
  const copy = source.cloneNode(true);
  for (const node of copy.querySelectorAll("[id], [name], [autofocus], [form]")) {
    node.removeAttribute("id");
    node.removeAttribute("name");
    node.removeAttribute("autofocus");
    node.removeAttribute("form");
  }
  for (const input of copy.querySelectorAll("input[type=password]")) input.value = "";
  layer.replaceChildren(copy);
  copy.scrollTop = source.scrollTop;
  const entries = source.querySelector(".entries");
  if (entries) copy.querySelector(".entries").scrollTop = entries.scrollTop;
}

export function NavPeel({ nav, view, workflow, collapsed }) {
  const canvas = useRef(null);
  const reflection = useRef(null);

  useLayoutEffect(() => {
    const back = reflection.current;
    if (!back.hidden) reflectPage(back.firstElementChild);
  }, [view, workflow, collapsed]);

  useLayoutEffect(() => {
    const menu = nav.current;
    const sheet = canvas.current;
    const back = reflection.current;
    const ctx = sheet.getContext("2d");
    const reduced = window.matchMedia("(prefers-reduced-motion: reduce)");
    let frame, last, height, top, scale;
    let progress = 0, hover = false, y = 0, targetY = 0;

    const gloss = document.createElement("canvas");
    gloss.width = 256;
    gloss.height = 1;
    const strip = gloss.getContext("2d");
    const gradient = strip.createLinearGradient(0, 0, gloss.width, 0);
    gradient.addColorStop(0, "#0003");
    gradient.addColorStop(0.28, "#8881");
    gradient.addColorStop(0.58, "#fff2");
    gradient.addColorStop(0.84, "#0002");
    gradient.addColorStop(0.97, "#0005");
    gradient.addColorStop(1, "#0009");
    strip.fillStyle = gradient;
    strip.fillRect(0, 0, gloss.width, 1);

    function draw() {
      ctx.clearRect(0, 0, sheet.width, sheet.height);
      if (!progress) {
        menu.style.removeProperty("clip-path");
        back.firstElementChild.replaceChildren();
        back.hidden = true;
        return;
      }
      if (back.hidden) {
        back.hidden = false;
        reflectPage(back.firstElementChild);
      }

      const edge = new Path2D();
      const inner = ["0 0"], outer = [];
      const span = Math.max(1, Math.min(height * 0.42, 280));
      const reach = Math.min(1, window.innerWidth / 1100);
      const peak = progress * (122 + 124 * reach);
      // Paint non-overlapping device-pixel rows to avoid seams on the fold.
      const rows = Math.ceil(height);
      for (let i = 0; i <= rows; i++) {
        const pos = i * height / rows;
        const bend = Math.exp(-(((pos - y) / span) ** 2));
        const left = progress * (88 + reach * (14 + 38 * bend));
        const right = progress * (122 + reach * (46 + 78 * bend));
        if (i % 4 === 0 || i === rows) {
          inner.push(left.toFixed(1) + "px " + pos + "px");
          outer.push(right.toFixed(1) + "px " + pos + "px");
          edge.lineTo(right, pos);
        }
        const start = Math.round(pos * scale);
        const end = Math.round((i + 1) * height / rows * scale);
        ctx.drawImage(gloss, left, start / scale, right - left, (end - start) / scale);
      }
      inner.push("0 100%");
      menu.style.clipPath = "polygon(" + inner.join(",") + ")";
      back.style.clipPath = "polygon(" + outer.concat(inner.slice(1, -1).reverse()).join(",") + ")";
      const tilt = (y / height - 0.5) * 10;
      back.firstElementChild.style.transform =
        `translateX(${peak}px) skewY(${tilt}deg) scaleX(-0.62)`;

      ctx.save();
      ctx.globalAlpha = progress;
      ctx.lineWidth = 2;
      ctx.shadowBlur = 18 * scale;
      ctx.shadowOffsetX = 6 * scale;
      ctx.shadowColor = "rgba(0,0,0,.7)";
      ctx.strokeStyle = "rgba(0,0,0,.38)";
      ctx.stroke(edge);
      const shadow = new Path2D(edge);
      shadow.lineTo(0, height);
      shadow.lineTo(0, 0);
      const page = new Path2D(edge);
      page.lineTo(sheet.width / scale, height);
      page.lineTo(sheet.width / scale, 0);
      ctx.clip(page);
      ctx.shadowBlur = 34 * scale;
      ctx.shadowOffsetX = 16 * scale;
      ctx.shadowColor = "rgba(0,0,0,.38)";
      ctx.fill(shadow);
      ctx.restore();
    }

    function animate(now) {
      frame = null;
      const open = hover || menu.matches(":has(:focus-visible)");
      const delta = last ? now - last : 16;
      last = now;
      const ease = reduced.matches ? 1 : 1 - Math.exp(-delta / 65);
      progress += (Number(open) - progress) * ease;
      y += (targetY - y) * ease;
      if (Math.abs(Number(open) - progress) < 0.005) progress = Number(open);
      draw();
      if (progress !== Number(open) || (open && Math.abs(targetY - y) > 0.5))
        schedule();
      else last = 0;
    }
    function schedule() {
      frame ??= requestAnimationFrame(animate);
    }
    function resize() {
      const rect = sheet.getBoundingClientRect();
      top = rect.top;
      height = rect.height;
      scale = window.devicePixelRatio || 1;
      sheet.width = Math.ceil(rect.width * scale);
      sheet.height = Math.ceil(height * scale);
      ctx.scale(scale, scale);
      draw();
    }
    function move(event) {
      if (event.pointerType === "touch" || event.buttons) return;
      const next = event.clientY >= top && event.clientX <= (hover ? 108 : 14);
      if (!next && !hover) return;
      targetY = event.clientY - top;
      if (!progress) y = targetY;
      hover = next;
      schedule();
    }
    function leave() {
      hover = false;
      schedule();
    }
    const observer = new ResizeObserver(resize);
    observer.observe(sheet);
    resize();
    window.addEventListener("pointermove", move);
    window.addEventListener("blur", leave);
    document.documentElement.addEventListener("pointerleave", leave);
    menu.addEventListener("focusin", schedule);
    menu.addEventListener("focusout", schedule);
    return () => {
      cancelAnimationFrame(frame);
      observer.disconnect();
      menu.style.removeProperty("clip-path");
      window.removeEventListener("pointermove", move);
      window.removeEventListener("blur", leave);
      document.documentElement.removeEventListener("pointerleave", leave);
      menu.removeEventListener("focusin", schedule);
      menu.removeEventListener("focusout", schedule);
    };
  }, [nav]);

  return (
    <>
      <div className="peelBack" ref={reflection} aria-hidden="true" hidden>
        <div inert />
      </div>
      <canvas className="navPeel" ref={canvas} aria-hidden="true" />
    </>
  );
}
