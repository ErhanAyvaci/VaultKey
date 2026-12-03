export function App() {
  return (
    <main className="mx-auto flex min-h-screen max-w-lg flex-col justify-center gap-4 p-8">
      <h1 className="text-3xl font-semibold">VaultKey</h1>
      <p>Yerel çalışan parola yöneticisi.</p>
      <p
        role="status"
        className="rounded-lg border border-amber-700 bg-amber-50 p-4 text-amber-950 dark:border-amber-400 dark:bg-amber-950 dark:text-amber-50"
      >
        Geliştirme sürümü: kasa özelliği henüz yok. Bu sürüme gerçek parola
        girmeyin.
      </p>
    </main>
  );
}
