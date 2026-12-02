const { chromium } = require('playwright');
const fs = require('fs');
(async () => {
  const svg = fs.readFileSync(process.argv[2], 'utf8');
  const out = process.argv[3];
  const b = await chromium.launch(); const p = await b.newPage();
  const shot = async (html, size, file) => {
    await p.setViewportSize({ width: size, height: size });
    await p.setContent(`<html><body style="margin:0;background:transparent">${html}</body></html>`);
    await p.screenshot({ path: file, omitBackground: true });
  };
  const img = (s) => svg.replace('<svg ', `<svg width="${s}" height="${s}" `);
  await shot(img(1024), 1024, `${out}/app-icon.png`);
  for (const [name, dot] of [['tray-ok', false], ['tray-alert', true]]) {
    const s = 64;
    const d = dot ? `<div style="position:absolute;right:0;top:0;width:26px;height:26px;border-radius:50%;background:#E5243B;border:4px solid #fff;box-sizing:border-box"></div>` : '';
    await shot(`<div style="position:relative;width:${s}px;height:${s}px">${img(s)}${d}</div>`, s, `${out}/${name}.png`);
  }
  await b.close();
})();
