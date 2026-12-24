// Кошторис: функції шаблону проти спільних прикладів tests/fixtures/estimate.json.
// Ті самі приклади перевіряє Rust (mobile/ffi/src/estimate.rs), тому телефон і
// Mac не розійдуться непомітно.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import {createRequire} from 'node:module';
import {fileURLToPath} from 'node:url';
import {openDesktop} from './helpers/desktop-boot.mjs';

const require = createRequire(import.meta.url);
const {chromium} = require(process.env.PLAYWRIGHT_MODULE || 'playwright');
const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const examples = JSON.parse(fs.readFileSync(path.join(root, 'tests', 'fixtures', 'estimate.json'), 'utf8'));
assert.ok(examples.length);

const browser = await chromium.launch(process.env.CHROMIUM ? {executablePath: process.env.CHROMIUM} : {});
try {
  const {ctx, page, errors} = await openDesktop(browser, {width: 1360});
  for (const {name, want, ...p} of examples) {
    const got = await page.evaluate(p => {
      window.FX_NOW = p.fx;
      const eur = invcEur();
      /* Відмова без курсу й округлення — як в invoiceCreate. */
      const inv = (ccy, taxed) => {
        if (ccy === 'UAH' && !(+p.usd) || ccy === 'EUR' && !eur) return null;
        const tot = invcRows(p, a => a, invcK(p, ccy, taxed, eur), ccy).reduce((s, x) => s + x.amount, 0);
        return Math.round(tot*100)/100;
      };
      return {net: pjSum(p, pjUSD), taxed: pjSum(p, pjTax), uah: pjSum(p, pjUAH), days: pjDays(p),
        invoice: {usd_net: inv('USD', false), usd_tax: inv('USD', true), uah_net: inv('UAH', false),
                  uah_tax: inv('UAH', true), eur_net: inv('EUR', false), eur_tax: inv('EUR', true)}, eur: eur || null};
    }, p);
    const flat = ({invoice, ...sums}) => ({...sums, ...invoice});
    const a = flat(got), b = flat(want);
    assert.deepEqual(Object.keys(a).sort(), Object.keys(b).sort(), name);
    // === замість Object.is: -0 і 0 — одна сума.
    for (const key of Object.keys(b))
      assert.ok(a[key] === b[key], `${name}: ${key} — у шаблоні ${a[key]}, у прикладі ${b[key]}`);
  }
  assert.deepEqual(errors, []);
  await ctx.close();
} finally {
  await browser.close();
}
console.log(`estimate: ${examples.length} прикладів збігаються`);
