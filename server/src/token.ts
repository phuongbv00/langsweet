// Device tokens: `lsf_<random id>.<HMAC of it>`. They are signed, so none has to be stored.

const encoder = new TextEncoder()

const base64url = (bytes: ArrayBuffer | Uint8Array) =>
  btoa(String.fromCharCode(...new Uint8Array(bytes))).replaceAll("+", "-").replaceAll("/", "_").replaceAll("=", "")

const hmacKey = (secret: string) =>
  crypto.subtle.importKey("raw", encoder.encode(secret), { name: "HMAC", hash: "SHA-256" }, false, ["sign", "verify"])

const sign = async (secret: string, text: string) => crypto.subtle.sign("HMAC", await hmacKey(secret), encoder.encode(text))

export async function issueToken(secret: string): Promise<string> {
  const id = base64url(crypto.getRandomValues(new Uint8Array(16)))
  return `lsf_${id}.${base64url(await sign(secret, `device:${id}`))}`
}

/** The device id of a token this server issued, else null. */
export async function deviceOf(secret: string, token: string): Promise<string | null> {
  const match = /^lsf_([\w-]{22})\.([\w-]{43})$/.exec(token)
  if (!match) return null
  const signature = Uint8Array.from(atob(match[2].replaceAll("-", "+").replaceAll("_", "/") + "="), (c) => c.charCodeAt(0))
  const valid = await crypto.subtle.verify("HMAC", await hmacKey(secret), signature, encoder.encode(`device:${match[1]}`))
  return valid ? match[1] : null
}

/** A keyed hash of the caller's network, so no address is stored. IPv6: its /64, one household. */
export async function networkOf(secret: string, ip: string): Promise<string> {
  return base64url(await sign(secret, `ip:${ip.includes(":") ? prefix64(ip) : ip}`)).slice(0, 22)
}

export function prefix64(ip: string): string {
  const [head, tail] = ip.toLowerCase().split("::")
  const left = head ? head.split(":") : []
  const right = tail ? tail.split(":") : []
  const groups = tail === undefined ? left : [...left, ...Array(Math.max(0, 8 - left.length - right.length)).fill("0"), ...right]
  return groups.slice(0, 4).map((g) => g.replace(/^0+(?=.)/, "")).join(":")
}
