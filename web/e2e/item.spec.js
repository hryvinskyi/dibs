// @ts-check
/**
 * An item's page in a real browser: the title in a claim's inspector opens it, it shows the item with
 * its pull request, its claim and its history, and it reports no content security policy violation
 * (the page fixture fails the case on one).
 */

import { expect, test } from './fixtures.js';
import { TITLES, seedWidgets } from './seed.js';
import { signIn } from './sign-in.js';

test("the title in a claim's inspector opens the item's page, which reports no policy violation", async ({
  page,
  yw,
}) => {
  const seeded = await seedWidgets(yw);
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/claims/${seeded.review}`);

  await page.locator('[data-region="inspector"] [data-inspector-heading] a').click();

  await expect(page).toHaveURL(`${yw.url}/ui/items/${seeded.review}`);
  const item = page.locator('[data-region="list"]');
  await expect(item.locator('h1')).toHaveText(TITLES.review);
  await expect(item).toContainText('Pull requests · 1');
  await expect(item.locator('a[href="https://github.com/acme/widgets/pull/12"]')).toBeVisible();
  await expect(item.getByRole('link', { name: 'See the claim' })).toHaveAttribute(
    'href',
    `/ui/claims/${seeded.review}`,
  );
  await expect(item).toContainText('started a review');
});
