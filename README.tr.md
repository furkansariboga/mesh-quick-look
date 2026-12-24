<img src="docs/icon.png" width="128" alt="">

# Mesh Quick Look

Finder'da bir simülasyon ağı (mesh) dosyası seçin ve boşluk tuşuna basın: ağ 3D
olarak, sonuçları renklerle birlikte açılır. Fare veya trackpad ile
yakınlaştırabilir, taşıyabilir ve döndürebilirsiniz. macOS içindir, ücretsiz ve
açık kaynaktır.

![Gerilmeye göre renklendirilmiş delikli bir levha ve renk ölçeği](docs/preview.png)

[English](README.md)

## Açtığı dosyalar

| Dosyalar | Uzantılar | Okunanlar |
| --- | --- | --- |
| VTK, eski biçim | `.vtk` | Metin ve ikili; yüzeyler, düzensiz, düzenli ve dik ağlar, görüntü verisi |
| VTK, XML | `.vtu` `.vtp` `.vts` `.vtr` `.vti` | Metin, base64 ve ham veri; zlib, LZ4 veya sıkıştırmasız; iki bayt sırası |
| Gmsh | `.msh` | Sürüm 2, 4.1 ve 4.2, metin ve ikili, düğüm ve eleman sonuçlarıyla |
| Abaqus girdi dosyası | `.inp` | Düğümler, elemanlar, kümeler, üretilen düğüm ve elemanlar, parçalar ve örnekleri (instance) |

- Katı elemanların dış yüzeyi gösterilir. Kabuklar, çizgiler ve noktalar da gösterilir.
- Kenarlarında düğüm olan (ikinci dereceden) elemanlar desteklenir.
- Sonuçlar bir renk ölçeği, en küçük ve en büyük değer ve sonucun adıyla gösterilir.
  Alttaki çubukta başka bir sonuç, bileşen veya zaman adımı seçebilirsiniz.
- Sonucu olmayan ağlar gruplarına, kümelerine veya parçalarına göre renklendirilir.
- Düğüm ve eleman sayısı üstte yazar.
- Finder'da küçük resimler de görünür.

## Kurulum

macOS 10.15 veya sonrası gerekir. Aynı uygulama hem Intel hem Apple silicon
Mac'lerde çalışır.

### Homebrew ile

```bash
brew install --cask furkansariboga/tap/mesh-quick-look
```

Homebrew macOS 10.15'te çalışmaz. Orada zip dosyasını kullanın.

### Zip ile

1. [Sürümler](../../releases) sayfasından `MeshQuickLook-….zip` dosyasını indirip açın.
2. **Mesh Quick Look** uygulamasını Uygulamalar klasörüne taşıyın.

### Uygulamayı bir kez açın

```bash
open "/Applications/Mesh Quick Look.app"
```

macOS, Quick Look eklentisini böyle bulur. Sonra Finder'da bir ağ dosyası seçip
boşluk tuşuna basın. Her güncellemeden sonra, `brew upgrade` dahil, uygulamayı yine
bir kez açın: açana kadar önizleme çalışmayabilir.

Uygulama yalnızca ad hoc imzalıdır ve Apple tarafından onaylanmış (notarized)
değildir, çünkü bunun için ücretli bir Apple hesabı gerekir. macOS ilk açılışta izin
vermezse Sistem Ayarları > Gizlilik ve Güvenlik bölümünde **Yine de Aç** seçeneğini
kullanın veya Terminal'de şunu çalıştırın:

```bash
xattr -dr com.apple.quarantine "/Applications/Mesh Quick Look.app"
```

Homebrew cask'ı bu işareti uygulamadan kaldırır, bu yüzden Gatekeeper onu denetlemez.
Bunu istemiyorsanız zip dosyasını kullanın.

## Kullanım

| | Trackpad | Fare |
| --- | --- | --- |
| Döndürme | Tıklayıp sürükleme | Sürükleme |
| Taşıma | İki parmak | Sağ veya orta tuşla ya da Shift ile sürükleme |
| Yakınlaştırma | İki parmağı açıp kapatma veya Option + iki parmak | Tekerlek veya Option ile sürükleme |
| Görüntüyü çevirme | İki parmakla çevirme | |
| Tümünü gösterme | Çift tıklama veya iki parmakla çift dokunma | Çift tıklama |

Alttaki çubuk sürüklemenin ne yapacağını değiştirir, standart görünümleri sunar ve
eleman kenarlarını açıp kapatır.

## Sınırlar

- `.inp` dosyalarında sonuç yoktur. `.odb` sonuç dosyaları desteklenmez.
- Önizleme yalnızca gösterilen dosyayı okuyabilir. Başka dosyalardaki veriler
  (`.inp` içinde `*INCLUDE`, `.pvtu` ve benzerleri) gösterilmez ve bu yazıyla belirtilir.
- İkinci dereceden elemanların eğri kenarları, düğümler arasında düz çizgilerle çizilir.
- Gmsh 1 ve 4.0 sürümü dosyaları desteklenmez. Başka tür `.msh` ve `.inp` dosyaları için
  bir mesaj gösterilir.
- 1,5 GB üzerindeki dosyalar açılmaz. 150 MB üzerindekiler için küçük resim yapılmaz.
- Çok büyük düzenli ağlar daha az çizgiyle çizilir.
- Uygulama macOS 10.15 için derlenir, ama henüz 10.15 kurulu bir Mac'te denenmedi.

## Gizlilik

Uygulama ağı kullanmaz. Eklentiler macOS korumalı alanında çalışır ve yalnızca
gösterilen dosyayı okuyabilir.

## İletişim

[Issues](../../issues) sayfası veya furkansaribogaci@gmail.com

## Lisans

[MIT](LICENSE). Uygulamadaki Rust kitaplıklarının lisansları
[third_party/NOTICES.md](third_party/NOTICES.md) dosyasında ve uygulamanın içindedir
(menüde **Show Licenses**).

VTK, Gmsh ve Abaqus adları yalnızca uygulamanın hangi dosyaları açtığını belirtmek
için kullanılır. Bu adlar sahiplerine aittir. Bu projenin onlarla bir bağı yoktur.
