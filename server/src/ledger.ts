import { DurableObject } from "cloudflare:workers"

/** Something a request uses up. */
export type Charge = {
  /** What it is counted under, e.g. "device:…". */
  key: string
  /** The most the request can use. */
  amount: number
  /** Per day. */
  limit: number
  /**
   * The limit can never be passed. Otherwise whoever has anything left may finish one more
   * request, so nobody is stuck with a remainder too small to use.
   */
  exact?: boolean
}

/** `refused`: which charge was over its limit. */
export type Reservation = { ok: true; id: string } | { ok: false; refused: number }

const today = () => new Date().toISOString().slice(0, 10)

/**
 * Counts what was used today, by device, by network and in total, of whatever is limited. There is one instance for
 * the whole service, so a budget is exact however many requests arrive at once.
 *
 * A request first reserves the most it can cost, then settles on what it did cost. If the
 * Worker dies in between, the reservation stands: the budget errs on the safe side.
 */
export class Ledger extends DurableObject<Env> {
  private sql = this.ctx.storage.sql

  constructor(ctx: DurableObjectState, env: Env) {
    super(ctx, env)
    // `held` is the older form of `reserved`; what it held stays counted.
    this.sql.exec(`
      CREATE TABLE IF NOT EXISTS used (day TEXT, key TEXT, amount REAL NOT NULL, PRIMARY KEY (day, key));
      CREATE TABLE IF NOT EXISTS reserved (id TEXT PRIMARY KEY, day TEXT, charges TEXT);
      DROP TABLE IF EXISTS held;
    `)
  }

  reserve(charges: Charge[]): Reservation {
    return this.ctx.storage.transactionSync((): Reservation => {
      const day = this.startDay()
      const refused = charges.findIndex(({ key, amount, limit, exact }) => {
        const used = this.used(day, key)
        return exact ? used + amount > limit : used >= limit
      })
      if (refused >= 0) return { ok: false, refused }
      const id = crypto.randomUUID()
      const held = charges.map(({ key, amount }) => [key, amount])
      this.sql.exec("INSERT INTO reserved VALUES (?, ?, ?)", id, day, JSON.stringify(held))
      for (const { key, amount } of charges) this.add(day, key, amount)
      return { ok: true, id }
    })
  }

  /** Replaces a reservation by what the request really used, in the order of its charges. */
  settle(id: string, amounts: number[]): void {
    this.ctx.storage.transactionSync(() => {
      const [row] = this.sql.exec<{ day: string; charges: string }>("DELETE FROM reserved WHERE id = ? RETURNING *", id).toArray()
      if (!row) return // settled already, or from a day that is over
      const held: [string, number][] = JSON.parse(row.charges)
      held.forEach(([key, amount], i) => amounts[i] !== amount && this.add(row.day, key, amounts[i] - amount))
    })
  }

  /** What was used today of `key`. */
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
    this.sql.exec("DELETE FROM reserved WHERE day < ?", day)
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
