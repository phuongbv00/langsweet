import { DurableObject } from "cloudflare:workers"

export type Limits = { deviceTokens: number; ipTokens: number; budget: number }

export type Reservation = { ok: true; id: string } | { ok: false; reason: "quota" | "budget" }

const BUDGET = "budget"

const today = () => new Date().toISOString().slice(0, 10)

/**
 * Counts what was used today, by device, by network and in total. There is one instance for
 * the whole service, so the budget is exact however many requests arrive at once.
 *
 * A request first reserves the most it can cost, then settles on what it did cost. If the
 * Worker dies in between, the reservation stands: the budget errs on the safe side.
 */
export class Ledger extends DurableObject<Env> {
  private sql = this.ctx.storage.sql

  constructor(ctx: DurableObjectState, env: Env) {
    super(ctx, env)
    this.sql.exec(`
      CREATE TABLE IF NOT EXISTS used (day TEXT, key TEXT, amount REAL NOT NULL, PRIMARY KEY (day, key));
      CREATE TABLE IF NOT EXISTS held (id TEXT PRIMARY KEY, day TEXT, device TEXT, ip TEXT, tokens REAL, cost REAL);
    `)
  }

  /** `tokens` and `cost` (USD) are the most the request can use. */
  reserve(device: string, ip: string, tokens: number, cost: number, limits: Limits): Reservation {
    return this.ctx.storage.transactionSync((): Reservation => {
      const day = this.startDay()
      if (this.used(day, BUDGET) + cost > limits.budget) return { ok: false, reason: "budget" }
      // Whoever has anything left may finish one more request, so nobody is stuck with a
      // remainder too small to use.
      if (this.used(day, device) >= limits.deviceTokens || this.used(day, ip) >= limits.ipTokens) {
        return { ok: false, reason: "quota" }
      }
      const id = crypto.randomUUID()
      this.sql.exec("INSERT INTO held VALUES (?, ?, ?, ?, ?, ?)", id, day, device, ip, tokens, cost)
      this.add(day, device, tokens)
      this.add(day, ip, tokens)
      this.add(day, BUDGET, cost)
      return { ok: true, id }
    })
  }

  /** Replaces a reservation by what the request really used. */
  settle(id: string, tokens: number, cost: number): void {
    this.ctx.storage.transactionSync(() => {
      const [held] = this.sql
        .exec<{ day: string; device: string; ip: string; tokens: number; cost: number }>("DELETE FROM held WHERE id = ? RETURNING *", id)
        .toArray()
      if (!held) return // settled already, or from a day that is over
      this.add(held.day, held.device, tokens - held.tokens)
      this.add(held.day, held.ip, tokens - held.tokens)
      this.add(held.day, BUDGET, cost - held.cost)
    })
  }

  /** Tokens used today by `key`. */
  usedToday(key: string): number {
    return this.used(today(), key)
  }

  /** Counts one more `key` today; false when there were `limit` already. */
  count(key: string, limit: number): boolean {
    return this.ctx.storage.transactionSync(() => {
      const day = this.startDay()
      if (this.used(day, key) >= limit) return false
      this.add(day, key, 1)
      return true
    })
  }

  /** Forgets the days before today. */
  private startDay(): string {
    const day = today()
    this.sql.exec("DELETE FROM used WHERE day < ?", day)
    this.sql.exec("DELETE FROM held WHERE day < ?", day)
    return day
  }

  private used(day: string, key: string): number {
    return this.sql.exec<{ amount: number }>("SELECT amount FROM used WHERE day = ? AND key = ?", day, key).toArray()[0]?.amount ?? 0
  }

  private add(day: string, key: string, amount: number) {
    this.sql.exec(
      "INSERT INTO used VALUES (?, ?, ?) ON CONFLICT (day, key) DO UPDATE SET amount = max(0, amount + excluded.amount)",
      day,
      key,
      amount,
    )
  }
}
