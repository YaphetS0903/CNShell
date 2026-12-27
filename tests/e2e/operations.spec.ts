import { expect, test } from "@playwright/test";

test.beforeEach(async ({ page }) => {
  await page.addInitScript(() =>
    localStorage.setItem("cnshell-welcome-seen", "1"),
  );
  await page.goto("/");
  await page.getByRole("button", { name: /演示服务器 developer@127/ }).click();
  await expect(page.getByRole("tab", { name: "预览终端" })).toBeVisible();
});
test("saves and restores a pinned workspace without closing the current tab", async ({
  page,
}) => {
  await page.getByRole("button", { name: /预览终端 会话操作/ }).click();
  await page.getByRole("menuitem", { name: "固定标签" }).click();
  const open = async () => {
    await page.getByRole("button", { name: "工作区布局" }).click();
    await page.getByRole("menuitem", { name: /工作区管理/ }).click();
  };
  await open();
  await page.getByLabel("工作区名称").fill("工作区 A");
  await page.getByRole("button", { name: "保存当前工作区" }).click();
  await page.getByRole("button", { name: "将当前布局存为新版" }).click();
  await expect(
    page.getByLabel("版本", { exact: true }).locator("option"),
  ).toHaveCount(2);
  await page.keyboard.press("Escape");
  await open();
  await page
    .getByRole("combobox", { name: "工作区", exact: true })
    .selectOption({ label: "工作区 A" });
  await page.getByLabel("版本", { exact: true }).selectOption("1");
  page.once("dialog", (dialog) => dialog.accept());
  await page.getByRole("button", { name: /打开此版本/ }).click();
  await expect(
    page.getByRole("tablist", { name: "打开的会话" }).getByRole("tab"),
  ).toHaveCount(2);
  await expect(page.locator('[aria-label="已固定"]')).toHaveCount(2);
});
test("opens monitoring and previews the selected host's service details", async ({
  page,
}) => {
  await page.getByRole("button", { name: "工作区布局" }).click();
  await page.getByRole("menuitem", { name: /监控中心/ }).click();
  const dialog = page.getByRole("dialog", { name: "监控中心" });
  await expect(dialog.getByText(/CPU 19.0%/)).toBeVisible();
  await dialog.getByRole("button", { name: "系统服务" }).click();
  await dialog.getByLabel("选择系统服务").selectOption("demo.service");
  await expect(dialog.getByText(/预览服务/)).toBeVisible();
  await dialog.getByRole("button", { name: "暂停采集" }).click();
  await expect(dialog.getByRole("button", { name: "继续采集" })).toBeVisible();
});
test("favorites are available after reopening the directory menu", async ({
  page,
}) => {
  const open = page.getByRole("button", { name: "目录收藏与最近访问" });
  await open.click();
  await page.getByRole("button", { name: "收藏当前目录" }).click();
  await page.keyboard.press("Escape");
  await open.click();
  await expect(page.getByRole("button", { name: "取消收藏" })).toBeVisible();
});
