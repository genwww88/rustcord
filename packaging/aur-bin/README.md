# AUR: rustcord-bin

Пакет ставит готовый бинарник из GitHub Releases, без компиляции.

## Локальная установка

```bash
cd packaging/aur-bin
makepkg -si
```

## Публикация в AUR

1. Зарегистрируйся на https://aur.archlinux.org и добавь SSH-ключ в профиль
   (Settings → SSH Public Key).
2. Склонируй пустой репозиторий пакета:

   ```bash
   git clone ssh://aur@aur.archlinux.org/rustcord-bin.git
   cd rustcord-bin
   ```

3. Скопируй сюда `PKGBUILD` и `.SRCINFO` из этой папки.
4. После каждого релиза обнови `pkgver` и контрольные суммы:

   ```bash
   updpkgsums
   makepkg --printsrcinfo > .SRCINFO
   ```

5. Закоммить и запушь:

   ```bash
   git add PKGBUILD .SRCINFO
   git commit -m "0.14.1"
   git push
   ```

После этого пакет ставится так: `yay -S rustcord-bin`.

## Примечания

- Сейчас в `sha256sums` стоит `SKIP`. Для AUR лучше заменить на реальные хеши
  (`updpkgsums`), иначе пакет помечается как небезопасный.
- `optdepends=grim` нужен только для демонстрации экрана в Wayland (Hyprland).
