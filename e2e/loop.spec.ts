import { expect, test, type Page } from "@playwright/test";
import { PNG } from "pngjs";

const caption = (page: Page) => page.getByLabel("Caption");

async function shoot(page: Page) {
  await page.goto("/");
  await expect(page.getByLabel("Switch camera")).toBeEnabled();
  await page.waitForFunction(() => (document.querySelector("video")?.videoWidth ?? 0) > 0);
  await page.getByLabel("Take photo").tap();
  await expect(page.getByLabel("Edit photo")).toBeVisible();
}

async function sendTo(page: Page, ...names: string[]) {
  await page.getByRole("button", { name: "Send to" }).tap();
  for (const name of names) await page.getByRole("checkbox", { name }).tap();
  await page.getByRole("dialog").getByRole("button", { name: /^Send/ }).tap();
}

/** Share of pixels that clearly differ, ignoring JPEG noise. */
function difference(a: Buffer, b: Buffer): number {
  const [x, y] = [PNG.sync.read(a), PNG.sync.read(b)];
  expect([x.width, x.height]).toEqual([y.width, y.height]);
  let changed = 0;
  for (let i = 0; i < x.data.length; i += 4) {
    const delta = Math.max(...[0, 1, 2].map((c) => Math.abs(x.data[i + c]! - y.data[i + c]!)));
    if (delta > 64) changed++;
  }
  return changed / (x.width * x.height);
}

test("take, caption, send, and view once", async ({ page }) => {
  await shoot(page);
  await page.touchscreen.tap(200, 420);
  await expect(caption(page)).toBeFocused();
  await page.keyboard.type("golden hour 🌅 down by the water, wish you were here");
  await page.touchscreen.tap(200, 200);
  await expect(caption(page)).not.toBeFocused();
  await sendTo(page, "Robin");

  // Straight back to the camera, with the snap arriving behind it.
  await expect(page.getByLabel("Take photo")).toBeVisible();
  await page.getByLabel(/^Friends, \d+ waiting/).tap();
  await page.getByRole("button", { name: /^Robin/ }).tap();
  await expect(page.getByRole("dialog", { name: /Photo from Robin/ })).toBeVisible();
  await page.touchscreen.tap(200, 400);

  await expect(page.getByRole("button", { name: /^Robin/ })).toContainText("Sent just now");
});

test("the photo sent is the photo on screen", async ({ page }) => {
  await shoot(page);
  await page.touchscreen.tap(200, 420);
  await page.keyboard.type("two lines of caption, long enough to wrap 🌊 and then some");
  await page.touchscreen.tap(200, 200);
  await expect(caption(page)).toHaveValue(/wrap 🌊 and/);
  await page.waitForTimeout(400);
  const area = { x: 0, y: 340, width: 412, height: 200 };
  const edited = await page.screenshot({ clip: area });
  // Guards the comparison itself: without the caption, the same area looks very different.
  await page.addStyleTag({ content: ".hide-caption .caption { opacity: 0 !important }" });
  await page.evaluate(() => document.body.classList.add("hide-caption"));
  expect(difference(edited, await page.screenshot({ clip: area }))).toBeGreaterThan(0.05);

  await sendTo(page, "Sam");
  await page.getByLabel(/^Friends, \d+ waiting/).tap();
  await page.getByRole("button", { name: /^Sam/ }).tap();
  await expect(page.locator(".viewer img")).toBeVisible();
  const viewed = await page.screenshot({ clip: area });

  expect(difference(edited, viewed)).toBeLessThan(0.002);
});

test("a caption can be dragged, and stays clear of the buttons", async ({ page }) => {
  await shoot(page);
  await page.touchscreen.tap(200, 420);
  await page.keyboard.type("drag me");
  await page.touchscreen.tap(200, 200);
  const bar = page.locator(".caption");
  // Let it finish sliding to where it was placed.
  await page.waitForTimeout(400);
  const box = (await bar.boundingBox())!;

  await page.mouse.move(200, box.y + 20);
  await page.mouse.down();
  await page.mouse.move(200, box.y - 130, { steps: 8 });
  await page.mouse.up();
  await expect.poll(async () => Math.round((await bar.boundingBox())!.y)).toBe(Math.round(box.y - 150));
  await expect(caption(page)).not.toBeFocused();

  await page.mouse.move(200, box.y - 130);
  await page.mouse.down();
  await page.mouse.move(200, 890, { steps: 8 });
  await page.mouse.up();
  const next = (await page.getByRole("button", { name: "Send to" }).boundingBox())!;
  await expect.poll(async () => { const b = (await bar.boundingBox())!; return b.y + b.height; }).toBeLessThanOrEqual(next.y);
});

test("back steps out one level at a time", async ({ page }) => {
  await shoot(page);
  await page.touchscreen.tap(200, 420);
  await page.keyboard.type("hi");
  await page.keyboard.press("Escape");
  await expect(caption(page)).not.toBeFocused();
  await page.getByRole("button", { name: "Send to" }).tap();
  await expect(page.getByRole("dialog")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toBeHidden();
  await expect(caption(page)).toHaveValue("hi");
  await page.keyboard.press("Escape");
  await expect(page.getByLabel("Take photo")).toBeVisible();
});

test("swiping opens and closes the inbox without taking a photo", async ({ page }) => {
  await page.goto("/");
  await expect(page.getByLabel("Switch camera")).toBeEnabled();
  const swipe = async (from: number, to: number) => {
    await page.mouse.move(from, 400);
    await page.mouse.down();
    await page.mouse.move(to, 404, { steps: 6 });
    await page.mouse.up();
  };
  await swipe(60, 360);
  await expect(page.getByRole("heading", { name: "Friends" })).toBeInViewport();
  await swipe(360, 60);
  await expect(page.getByRole("heading", { name: "Friends" })).not.toBeInViewport();
  await expect(page.getByLabel("Take photo")).toBeVisible();
});

test("a photo that can't be shown isn't used up", async ({ page }) => {
  await page.addInitScript(() => {
    const decode = HTMLImageElement.prototype.decode;
    let first = true;
    HTMLImageElement.prototype.decode = function () {
      if (!first) return decode.call(this);
      first = false;
      return Promise.reject(new Error("unreadable"));
    };
  });
  await shoot(page);
  await sendTo(page, "Robin");
  await page.getByLabel(/^Friends, \d+ waiting/).tap();

  await page.getByRole("button", { name: /^Robin/ }).tap();
  await expect(page.getByRole("status")).toContainText("try again");
  await page.getByRole("button", { name: /^Robin/ }).tap();
  await expect(page.getByRole("dialog", { name: /Photo from Robin/ })).toBeVisible();
});
