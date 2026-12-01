# Wiki Tracker (prototipe)

Aplikasi offline untuk melacak progres collection Atlantica Eternal INA.
Rust + [Slint](https://slint.dev/). Sekarang untuk Windows; Android menyusul.

<img width="1182" height="792" alt="image" src="https://github.com/user-attachments/assets/ec42b5f5-b8e0-4dba-bbb8-26657be8b527" />

## Memakai

Unduh ZIP yang sesuai dengan Windows Anda, lalu ekstrak ke folder milik Anda (bukan `Program Files`):

| ZIP | Untuk |
|---|---|
| `WikiTracker-win64-...zip` | Windows 10/11 64-bit (hampir semua PC) |
| `WikiTracker-win32-...zip` | Windows 10 32-bit |

Cek jenis Windows di Settings > System > About > System type. Isi tiap ZIP sama:

| File | Isi | Cara update |
|---|---|---|
| `wikitracker.exe` | aplikasi | timpa file ini |
| `data.pack` | data collection dan ikon | timpa file ini |
| `Baca dulu.txt` | petunjuk untuk pemain | |

Windows bisa memperingatkan "Windows protected your PC" karena aplikasi belum bertanda tangan
digital: klik **More info**, lalu **Run anyway**. Windows 7 dan 8 tidak didukung.

Progres pemain disimpan di `%APPDATA%\wikitracker\progress.json`, jadi tidak ikut tertimpa.
Kalau file itu rusak, aplikasi menyimpannya sebagai `progress.unreadable-N.json` dan mulai kosong.
File dari versi tanpa karakter otomatis menjadi **Character 1**; aslinya disalin ke
`progress.format1.json`. File dari versi yang lebih baru ditolak, tidak ditimpa.

## Karakter

Satu profil per karakter, boleh dari akun mana saja, tanpa batas jumlah. Tiap karakter punya
centang, urutan prioritas, pilihan bonus dan class, serta Hide completed sendiri. Nama maksimal
30 huruf dan tidak boleh sama. Karakter terakhir tidak bisa dihapus; hapus selalu minta konfirmasi.

## Memindahkan progres

- **Export progress:** menyimpan semua karakter, atau karakter yang sedang dibuka saja, ke satu file
  `.json`. Tidak bisa disimpan ke folder milik aplikasi.
- **Import progress:** membaca file itu (juga `progress.json` versi lama). Isinya ditampilkan dulu.
  Kalau ada nama yang sama: **Keep both** menambahkannya dengan nama bernomor, **Replace** menimpa
  yang ada. Karakter tidak pernah dihapus. Progres sebelum import disalin ke
  `progress.before-import.json`.

## Memperbarui data dari aplikasi

**Import pack** memeriksa file, menampilkan versinya (dan memperingatkan kalau lebih lama atau ada
item tercentang yang tidak ada di dalamnya), lalu menimpa `data.pack` di samping aplikasi. Pack
sebelumnya disimpan sebagai `data.pack.previous`. Kalau `data.pack` rusak atau hilang, tombol yang
sama muncul di layar kesalahan. Aplikasi harus berada di folder yang bisa ditulisi (jangan di
`Program Files`).

## Prioritas

Urutan default: set Guide, lalu set lain yang sumbernya diketahui, lalu yang sumbernya belum
diketahui; set yang sudah selesai paling bawah. Di dalam tiap kelompok: paling dekat selesai,
lalu bonus terbesar untuk efek yang dipilih.

- Mencentang item **tidak** langsung mengacak urutan; tekan **Sort again**, atau buka ulang aplikasi.
- Begitu sebuah set dipindahkan, urutan karakter itu menjadi buatan pemain sampai **Reset to default**.
- Memilih satu efek di **Bonus** hanya menampilkan set yang memberi efek itu.
- Class **For everyone** hanya menghitung bonus untuk semua class.
- Angka prioritas adalah posisi di daftar lengkap, jadi bisa loncat saat daftar disaring.

## Membuat data.pack baru

Data tetap diedit di Supabase wiki, lalu:

```
python tools/build_pack.py
```

Hasilnya `dist/data.pack`. Skrip hanya membaca (memakai kunci publik dari `assets/config.js`
di folder wiki), mengambil daftar set Guide dari skrip wiki, dan ikon dari folder wiki.
Folder wiki lain: `--wiki "D:/folder/wiki"`.

Progres menempel pada ID set dan item. **Jangan impor ulang data wiki dengan `--replace`**,
karena ID berubah dan progres pemain tidak cocok lagi.

## Ikon dan paket untuk pemain

```
python tools/make_icon.py     # hanya kalau logo wiki berubah; butuh Pillow
python tools/package.py       # setelah kedua cargo build (lihat bawah) dan build_pack.py
```

`make_icon.py` menggambar ikon dari lapisan logo wiki (versi diam). Ukuran kecil tanpa tulisan
keliling karena tidak terbaca. `package.py` membuat dua ZIP, `dist/WikiTracker-win64-<versi>-data-<data>.zip`
dan `dist/WikiTracker-win32-<versi>-data-<data>.zip`, masing-masing berisi aplikasi, `data.pack`, dan
petunjuk untuk pemain (`tools/baca-dulu.txt`). Skrip berhenti kalau salah satu build lebih tua dari kodenya.

## Membangun aplikasi

Perlu Rust dan C++ build tools Visual Studio.

```
cargo test --release
cargo build --release                                  # 64-bit
rustup target add i686-pc-windows-msvc                 # sekali saja
cargo build --release --target i686-pc-windows-msvc    # 32-bit
```

Hasilnya `target\release\wikitracker.exe` (64-bit) dan
`target\i686-pc-windows-msvc\release\wikitracker.exe` (32-bit). Kalau kompilasi berhenti dengan
"alloc error", memori habis: ulangi dengan `-j 2`.

Untuk pengujian, `WIKITRACKER_DATA_DIR` dan `WIKITRACKER_PACK` mengganti lokasi progres dan pack.

## Susunan kode

| File | Isi |
|---|---|
| `src/model.rs` | data, progres, prioritas, total bonus (tanpa tampilan, dipakai juga untuk HP nanti) |
| `src/pack.rs` | membaca dan memeriksa `data.pack` |
| `src/store.rs` | karakter dan penyimpanan progres |
| `src/transfer.rs` | export dan import progres |
| `src/app.rs` | menghubungkan jendela dengan data |
| `ui/app.slint` | tampilan |

## Belum ada

Tanda tangan digital dan Android.

## Lisensi

Kode aplikasi: MIT (lihat `LICENSE`).

## Lisensi Slint

Dipakai dengan lisensi Royalty-free: halaman **About** menampilkan atribusi Slint dan tidak boleh dihapus.
