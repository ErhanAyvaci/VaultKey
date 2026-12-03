// Biçim v1'i Rust çekirdeğinden bağımsız olarak doğrular (Node crypto/OpenSSL).
// HChaCha20 yalnızca bu testte, XChaCha20'yi Node'un ChaCha20-Poly1305'ine bağlamak içindir.
import {
  argon2Sync,
  createDecipheriv,
  createHash,
  hkdfSync,
} from "node:crypto";
import { readFileSync } from "node:fs";
import { expect, it } from "vitest";

function hchacha20(key: Buffer, nonce: Buffer): Buffer {
  const s = new Uint32Array(16);
  s.set([0x61707865, 0x3320646e, 0x79622d32, 0x6b206574]);
  for (let i = 0; i < 8; i++) s[4 + i] = key.readUInt32LE(i * 4);
  for (let i = 0; i < 4; i++) s[12 + i] = nonce.readUInt32LE(i * 4);
  const at = (i: number) => s[i] ?? 0;
  const mix = (a: number, b: number, d: number, r: number) => {
    s[a] = at(a) + at(b);
    const x = at(d) ^ at(a);
    s[d] = (x << r) | (x >>> (32 - r));
  };
  const quarter = (a: number, b: number, c: number, d: number) => {
    mix(a, b, d, 16);
    mix(c, d, b, 12);
    mix(a, b, d, 8);
    mix(c, d, b, 7);
  };
  for (let i = 0; i < 10; i++) {
    for (let c = 0; c < 4; c++) quarter(c, 4 + c, 8 + c, 12 + c);
    for (let c = 0; c < 4; c++)
      quarter(c, 4 + ((c + 1) % 4), 8 + ((c + 2) % 4), 12 + ((c + 3) % 4));
  }
  const out = Buffer.alloc(32);
  [0, 1, 2, 3, 12, 13, 14, 15].forEach((w, i) =>
    out.writeUInt32LE(at(w), i * 4),
  );
  return out;
}

function open(key: Buffer, nonce: Buffer, aad: Buffer, sealed: Buffer): Buffer {
  const decipher = createDecipheriv(
    "chacha20-poly1305",
    hchacha20(key, nonce.subarray(0, 16)),
    Buffer.concat([Buffer.alloc(4), nonce.subarray(16)]),
    { authTagLength: 16 },
  );
  const body = sealed.subarray(0, -16);
  decipher.setAAD(aad, { plaintextLength: body.length });
  decipher.setAuthTag(sealed.subarray(-16));
  return Buffer.concat([decipher.update(body), decipher.final()]);
}

function base32(text: string): Buffer {
  const alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
  const bits = Array.from(text.replaceAll("-", ""))
    .map((c) => alphabet.indexOf(c).toString(2).padStart(5, "0"))
    .join("");
  return Buffer.from((bits.match(/.{8}/g) ?? []).map((b) => parseInt(b, 2)));
}

it.each([
  { name: "v1.txt", slots: 2, kdf: [131072, 3, 1] },
  { name: "v1-single.txt", slots: 1, kdf: [65536, 4, 2] },
])("$name belgelenen biçimle açılır", ({ name, slots, kdf }) => {
  const [password = "", recovery = "", hex = ""] = readFileSync(
    `crates/vaultkey-core/tests/vectors/${name}`,
    "utf8",
  ).split("\n");
  const file = Buffer.from(hex, "hex");
  const slot = (i: number) => file.subarray(36 + i * 104, 140 + i * 104);
  const unwrap = (kek: Buffer, s: Buffer) =>
    open(
      kek,
      s.subarray(32, 56),
      Buffer.concat([
        file.subarray(0, 10),
        file.subarray(12, 28),
        s.subarray(0, 32),
      ]),
      s.subarray(56),
    );

  expect(file.toString("ascii", 0, 8)).toBe("VAULTKEY");
  expect([...file.subarray(8, 12)]).toEqual([1, 0, slots, 0]);
  const p = slot(0);
  const [memory = 0, passes = 0, parallelism = 0] = kdf;
  expect([4, 8, 12].map((o) => p.readUInt32LE(o))).toEqual(kdf);
  const passwordKek = argon2Sync("argon2id", {
    message: Buffer.from(password.normalize("NFC")),
    nonce: p.subarray(16, 32),
    parallelism,
    tagLength: 32,
    memory,
    passes,
  });
  const dek = unwrap(passwordKek, p);

  if (slots === 2) {
    const raw = base32(recovery);
    const check = createHash("sha256")
      .update("VaultKey/v1/recovery-check")
      .update(raw.subarray(0, 32))
      .digest();
    expect(raw.subarray(32)).toEqual(check.subarray(0, 3));
    const r = slot(1);
    const recoveryKek = Buffer.from(
      hkdfSync(
        "sha256",
        raw.subarray(0, 32),
        r.subarray(16, 32),
        "VaultKey/v1/recovery-kek",
        32,
      ),
    );
    expect(unwrap(recoveryKek, r).equals(dek)).toBe(true);
  }

  const at = 36 + slots * 104;
  const body = open(
    dek,
    file.subarray(at, at + 24),
    file.subarray(0, at),
    file.subarray(at + 24),
  );
  expect(JSON.parse(body.toString("utf8"))).toMatchObject({
    schema: 1,
    saved_at: 1700000001,
    entries: [{ title: "Örnek", password: "sentetik-deger" }],
  });
});
