import { expect, test, type Page } from "@playwright/test";

/** Kept in test-results, to look over the screens without a phone. */
const picture = (page: Page, name: string) => page.screenshot({ path: `test-results/screens/${name}.png`, animations: "disabled" });
const server = (page: Page) => page.getByLabel("Your Matrix server");

test("a new account, made on the server's own page", async ({ page }) => {
  await page.goto("/?new");
  await picture(page, "1-welcome");
  await page.getByRole("button", { name: /No server yet/ }).tap();
  await expect(page.getByRole("button", { name: "Continue to matrix.org" })).toBeVisible();
  await picture(page, "2-oauth");
  await page.getByRole("button", { name: "Create an account" }).tap();
  await expect(page.getByText("Finish in your browser")).toBeVisible();
  await picture(page, "3-browser");
  await page.evaluate(() => dispatchEvent(new Event("signed-in-elsewhere")));

  await page.getByRole("button", { name: "Make a recovery key" }).tap();
  await expect(page.getByLabel("Recovery key", { exact: true })).toContainText("EsTb");
  await picture(page, "4-recovery-key");
  await page.getByRole("button", { name: "I’ve saved it" }).tap();

  // Straight to the camera, with somewhere to go from there.
  await expect(page.getByLabel("Take photo")).toBeVisible();
  await expect(page.getByRole("dialog", { name: "Notifications" })).toBeVisible();
  await page.waitForTimeout(400);
  await picture(page, "4b-notifications");
  await page.getByRole("button", { name: "Turn on notifications" }).tap();
  await page.getByLabel("Friends, 0 waiting").tap();
  await page.waitForTimeout(400);
  await picture(page, "5-nobody-yet");
  await page.getByRole("button", { name: "Add a friend" }).last().tap();
  await page.getByLabel("Name or Matrix ID").fill("jam");
  await page.getByRole("button", { name: "Add Jamie" }).tap();
  await expect(page.getByText("Asked")).toBeVisible();
  await picture(page, "6-add-friend");
  await page.getByRole("button", { name: "Back", exact: true }).tap();
  await expect(page.getByRole("button", { name: /^Jamie/ })).toContainText("Hasn’t accepted yet");
});

test("an existing account, with a password and a recovery key", async ({ page }) => {
  await page.goto("/?new");
  await server(page).fill("@me:example.org");
  await expect(page.getByRole("button", { name: "Continue with Example Inc" })).toBeVisible();
  await expect(page.getByLabel("Username")).toHaveValue("me");
  await page.getByLabel("Password").fill("wrong");
  await page.getByRole("button", { name: "Sign in" }).tap();
  await expect(page.getByRole("alert")).toHaveText("Wrong username or password.");
  await picture(page, "7-password");
  await page.getByLabel("Password").fill("secret");
  await page.getByRole("button", { name: "Sign in" }).tap();

  await page.getByRole("textbox", { name: "Recovery key" }).fill("nope");
  await page.getByRole("button", { name: "Continue" }).tap();
  await expect(page.getByRole("alert")).toContainText("doesn’t match");
  await picture(page, "8-enter-recovery-key");
  await page.getByRole("textbox", { name: "Recovery key" }).fill("right");
  await page.getByRole("button", { name: "Continue" }).tap();
  await expect(page.getByLabel("Take photo")).toBeVisible();
});

test("servers that are wrong, or need a client ID", async ({ page }) => {
  await page.goto("/?new");
  await server(page).fill("nothing.example.org");
  await expect(page.getByRole("alert")).toContainText("no Matrix server");
  await server(page).fill("closed.example.org");
  await page.getByRole("button", { name: "Continue to closed.example.org" }).tap();
  await expect(page.getByRole("alert")).toContainText("client ID");
  await page.getByLabel("Client ID").fill("abc");
  await page.getByRole("button", { name: "Continue to closed.example.org" }).tap();
  await expect(page.getByText("Finish in your browser")).toBeVisible();
  await page.getByRole("button", { name: "Cancel" }).tap();
  await expect(server(page)).toHaveValue("closed.example.org");
});

test("recovery can wait, and is still there in settings", async ({ page }) => {
  await page.goto("/?new");
  await server(page).fill("example.org");
  await page.getByLabel("Username").fill("me");
  await page.getByLabel("Password").fill("secret");
  await page.getByRole("button", { name: "Sign in" }).tap();
  await page.getByRole("button", { name: "Later" }).tap();
  await page.getByRole("button", { name: "Not now" }).tap();
  await page.getByLabel("Friends, 0 waiting").tap();
  await page.getByRole("button", { name: "Settings" }).tap();
  // So can notifications.
  await expect(page.getByText("Off. Photos wait")).toBeVisible();
  await page.getByRole("button", { name: "Turn on" }).tap();
  await expect(page.getByText("On, for new photos")).toBeVisible();
  await page.getByRole("radio", { name: "10 seconds" }).tap();
  await picture(page, "9-settings");
  await page.getByRole("button", { name: "Enter key" }).tap();
  await page.getByRole("textbox", { name: "Recovery key" }).fill("right");
  await page.getByRole("button", { name: "Continue" }).tap();
  await expect(page.getByText("You can get back in")).toBeVisible();

  // The new default applies to the next photo.
  await page.getByRole("button", { name: "Back", exact: true }).tap();
  await page.getByLabel("Back to camera").tap();
  await page.getByLabel("Take photo").tap();
  await expect(page.getByLabel(/Visible for 10 seconds/)).toBeVisible();
  await page.getByLabel("Discard photo").tap();

  await page.getByLabel(/^Friends, \d+ waiting/).tap();
  await page.getByRole("button", { name: "Settings" }).tap();
  await page.getByRole("button", { name: "Sign out" }).tap();
  await page.getByRole("dialog", { name: "Sign out" }).getByRole("button", { name: "Sign out" }).tap();
  await expect(server(page)).toBeVisible();
});

test("answering invitations and removing someone", async ({ page }) => {
  await page.goto("/");
  await page.getByLabel("Friends, 1 waiting").tap();
  await page.waitForTimeout(400);
  await picture(page, "10-friends");
  await page.getByRole("button", { name: "Accept", exact: true }).tap();
  await expect(page.getByRole("list", { name: "Friends" }).getByRole("button", { name: /^Kim/ })).toBeVisible();
  await page.getByRole("button", { name: "More about Kim" }).tap();
  await picture(page, "11-friend");
  await page.getByRole("button", { name: "Remove or block" }).tap();
  await page.getByRole("button", { name: "Remove", exact: true }).tap();
  await expect(page.getByRole("button", { name: /^Kim/ })).toBeHidden();
});

test("tapping through several photos from one friend", async ({ page }) => {
  await page.goto("/");
  for (let i = 0; i < 2; i++) {
    await expect(page.getByLabel("Switch camera")).toBeEnabled();
    await page.waitForFunction(() => (document.querySelector("video")?.videoWidth ?? 0) > 0);
    await page.getByLabel("Take photo").tap();
    await page.getByRole("button", { name: "Send to" }).tap();
    await page.getByRole("checkbox", { name: "Robin" }).tap();
    if (!i) await picture(page, "12-send-to");
    await page.getByRole("dialog").getByRole("button", { name: /^Send/ }).tap();
  }
  await page.getByLabel(/^Friends, \d+ waiting/).tap();
  await expect(page.getByRole("button", { name: /^Robin/ })).toContainText("2 new photos");
  await page.getByRole("button", { name: /^Robin/ }).tap();
  const viewer = page.getByRole("dialog", { name: /Photo from Robin/ });
  await expect(viewer).toBeVisible();
  const first = await viewer.locator("img").getAttribute("src");
  await page.touchscreen.tap(200, 400);
  await expect(viewer.locator("img")).not.toHaveAttribute("src", first!);
  await page.touchscreen.tap(200, 400);
  await expect(viewer).toBeHidden();
  await expect(page.getByRole("button", { name: /^Robin/ })).toContainText("Sent just now");
});

test("tapping a notification shows that friend's photo", async ({ page }) => {
  const tap = () => page.evaluate(() => dispatchEvent(new CustomEvent("notification-tapped", { detail: "@robin:example.org" })));
  await page.goto("/");
  await expect(page.getByLabel("Switch camera")).toBeEnabled();
  await page.waitForFunction(() => (document.querySelector("video")?.videoWidth ?? 0) > 0);
  await page.getByLabel("Take photo").tap();
  // Not while there's one of your own to finish.
  await tap();
  await expect(page.getByRole("button", { name: "Send to" })).toBeVisible();
  await page.getByRole("button", { name: "Send to" }).tap();
  await page.getByRole("checkbox", { name: "Robin" }).tap();
  await page.getByRole("dialog").getByRole("button", { name: /^Send/ }).tap();
  await expect(page.getByLabel("Friends, 2 waiting")).toBeVisible();

  await tap();
  const viewer = page.getByRole("dialog", { name: /Photo from Robin/ });
  await expect(viewer).toBeVisible();
  await page.touchscreen.tap(200, 400);
  await expect(viewer).toBeHidden();
  await expect(page.getByRole("list", { name: "Friends", exact: true })).toBeVisible();
});

test("phones that can't have notifications say why", async ({ page }) => {
  await page.goto("/?push=unavailable");
  await page.getByLabel(/^Friends, \d+ waiting/).tap();
  await page.getByRole("button", { name: "Settings" }).tap();
  await expect(page.getByText("no push service")).toBeVisible();
});
