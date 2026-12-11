import { test as base, expect, type APIRequestContext, type Page } from "@playwright/test";

import { API_PORT, WEB_PORT } from "../lib/ports";

/// Payments on the website only (docs/STRIPE_CARD_PAYMENTS_PLAN.md, Phases 2
/// and 5). The apps never take payment: they send people to "My tickets" on
/// the website. This walks that page and the club's Card payments page:
///
/// - a member with an unpaid ticket finds it under My tickets, with a Pay link
///   that opens the ticket's own page;
/// - the secretary sees the club's Stripe status and how it works; a member
///   sees the status and is told only the secretary can change it;
/// - an app-style pay request (no website origin) is refused with
///   `pay_on_website`.
///
/// Self-contained, against any local stack with no Stripe keys (nothing is
/// charged):
///
///   ./scripts/start.sh --no-ios
///   cd e2e && npx playwright test tests/card-payments.spec.ts
const WEB = process.env.WEB_BASE ?? `http://localhost:${WEB_PORT}`;
const API = `${process.env.API_BASE ?? `http://localhost:${API_PORT}`}/api/v1`;
const STAMP = Date.now();
const PASSWORD = "password123";

const test = base.extend({});
if (process.env.CHROME_BIN) {
  test.use({ launchOptions: { executablePath: process.env.CHROME_BIN } });
}

type Session = { access_token: string; refresh_token: string; user: { id: string; name: string } };

async function signup(request: APIRequestContext, name: string): Promise<Session & { email: string }> {
  const email = `e2e-card-${STAMP}-${name.toLowerCase().replace(/\W+/g, "-")}@t.test`;
  const res = await request.post(`${API}/auth/signup`, { data: { name, email, password: PASSWORD } });
  expect(res.ok(), `signed up ${name}`).toBeTruthy();
  return { ...(await res.json()), email };
}

async function call(request: APIRequestContext, s: Session, method: string, path: string, data?: unknown) {
  const res = await request.fetch(`${API}${path}`, {
    method,
    data,
    headers: { Authorization: `Bearer ${s.access_token}` },
  });
  return { status: res.status(), body: res.status() === 204 ? null : await res.json().catch(() => null) };
}

async function signIn(page: Page, s: Session) {
  await page.goto(`${WEB}/login`);
  await page.evaluate(
    ([a, r, u]) => {
      localStorage.setItem("fishers_access_token", a as string);
      localStorage.setItem("fishers_refresh_token", r as string);
      localStorage.setItem("fishers_user", JSON.stringify(u));
      localStorage.setItem(`fishers:quick-start:${(u as { id: string }).id}`, "1");
    },
    [s.access_token, s.refresh_token, s.user],
  );
}

test("My tickets lists what to pay on the website, and the club's Card payments page", async ({ browser, request }) => {
  const sec = await signup(request, "Card Secretary");
  const member = await signup(request, "Card Member");
  const club = (await call(request, sec, "POST", "/clubs", { name: `Card CC ${STAMP}`, sport_types: ["cricket"] })).body;
  await call(request, sec, "POST", `/clubs/${club.id}/members`, { identifier: member.email, role: "member" });
  const event = (
    await call(request, sec, "POST", "/events", {
      club_id: club.id, sport: "cricket", event_subtype: "social", title: `Quiz night ${STAMP}`,
      start_at: "2027-02-20T19:00:00Z", end_at: "2027-02-20T22:00:00Z",
      ticket_price_cents: 750, ticket_capacity: 30, guests_allowed: 0,
    })
  ).body;
  const ticket = (await call(request, member, "POST", `/events/${event.id}/tickets`, { guests: 0 })).body;

  // An app asking to pay is told to use the website.
  const refused = await call(request, member, "POST", `/tickets/${ticket.id}/pay`, {});
  expect(refused.status).toBe(409);
  expect(refused.body.code).toBe("pay_on_website");

  // --- the member: My tickets -------------------------------------------
  const memberCtx = await browser.newContext();
  const page = await memberCtx.newPage();
  await signIn(page, member);
  await page.goto(`${WEB}/tickets`);
  const unpaid = page.getByTestId("tickets-unpaid");
  await expect(unpaid).toContainText(`Quiz night ${STAMP}`);
  await expect(unpaid).toContainText("£7.50");
  await unpaid.getByRole("link", { name: "Pay" }).click();
  await expect(page).toHaveURL(new RegExp(`/events/${event.id}/tickets`));

  // The member can see the club's card status but not change it.
  await page.goto(`${WEB}/clubs/${club.id}/card-payments`);
  await expect(page.getByTestId("card-payments-status")).toContainText("Not connected");
  await expect(page.getByTestId("card-payments-status")).toContainText("Only the club secretary");
  await expect(page.getByRole("button", { name: "Connect Stripe" })).toHaveCount(0);
  await memberCtx.close();

  // --- the secretary: from the club page to Card payments ------------------
  const secCtx = await browser.newContext();
  const secPage = await secCtx.newPage();
  await signIn(secPage, sec);
  await secPage.goto(`${WEB}/clubs/${club.id}`);
  await secPage.getByTestId("card-payments-link").getByRole("link").click();
  await expect(secPage).toHaveURL(new RegExp(`/clubs/${club.id}/card-payments`));
  const status = secPage.getByTestId("card-payments-status");
  await expect(status.locator("[data-state]")).toHaveAttribute("data-state", "not_connected");
  await expect(status).not.toContainText("Only the club secretary");
  await expect(secPage.getByText("How it works")).toBeVisible();
  await secCtx.close();
});
