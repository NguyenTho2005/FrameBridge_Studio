function draw(g, a) {
  const q = g.tau * a.z;
  const r = 34;
  const cx = r * Math.cos(q), cy = r * Math.sin(q);
  const px = cx + Math.sqrt(Math.max(0, 95 * 95 - cy * cy));
  g.plate(-145, -110, 290, 18, g.body);
  g.wheel(0, 0, 48, q, g.accent);
  g.rod(cx, cy, px, 0, 10, g.steel);
  g.rect(px - 13, -58, 26, 58, g.cold, g.ink, 2);
  g.line([-100, -58, 100, -58], g.ink, 4);
  g.bolt(0, 0, 4);
  g.spark(px, -62, 3 + 3 * Math.abs(Math.sin(q * 2)));
}
