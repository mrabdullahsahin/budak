# Budak

[Tarayıcında dene](https://mrabdullahsahin.github.io/budak/tr/) · [Diğer istemcilerle karşılaştırma](https://mrabdullahsahin.github.io/budak/tr/karsilastirma/) · [English](README.md)

Bütün repoların için ücretsiz, kaynağı açık bir masaüstü uygulaması: commit graph, issue'lar ve pull request'ler tek yerde. **GitHub**, **GitHub Enterprise**, **GitLab.com** ve **kendi sunucundaki GitLab** ile, Windows, macOS ve Linux'ta çalışır.

*Budak*, ağaçta dalın çıktığı yerdir.

![Budak'ta bir reponun commit graph'ı](docs/screenshot.tr.png)

> **Erken sürüm.** Budak satır seçip commit'lemekten rebase'e kadar günlük Git işlerini yapar, istekleri inceler. Henüz çok kişi kullanmadı; önemli işlerini push'lamayı ihmal etme. Sıradakiler [yol haritasında](ROADMAP.md) (İngilizce).

## Şu an neler yapıyor?

- Seçtiğin klasörlerdeki bütün repoları bulur; dalı, son commit'i, commit'lenmemiş değişiklikleri ve uzak daldan kaç commit ileride veya geride olduğunu gösterir
- Bütün dalların ve tag'lerin commit graph'ını çizer, her commit'in dosyalarını ve farkını gösterir
- Dosyaları, dosyanın bir parçasını veya tek tek satırları seçip commit'ler
- Dal açar, değiştirir, yeniden adlandırır ve siler; yarım işi stash'ler
- Merge, rebase, cherry-pick ve revert yapar, çakışmaları parça parça çözdürür
- Yalnızca bilgisayarında olan commit'lerin sırasını ve iletisini değiştirir, birleştirir, çıkarır
- Bunların hepsini geri alır ve yineler, attığın değişiklikleri yaklaşık bir ay saklar
- Bir dosyanın geçmişini ve her satırı en son kimin değiştirdiğini gösterir
- Commit'leri mesaja, yazara, kimliğe veya değişen dosyaya göre arar
- Var olan Git kimlik bilgilerinle pull ve push yapar, sunucudaki geçmişi asla zorla değiştirmez
- Bütün hesaplarındaki issue ve istekleri tek gelen kutusunda toplar
- Issue açar, kapatır, etiketler, birine atar, yorum yazar
- Pull ve merge request açar, gerekiyorsa önce dalını push'lar
- Denemen için bir isteğin dalına geçer, fork'tan gelse bile
- Pull ve merge request'leri inceler: değişiklikler, satıra yorum, onay ve birleştirme
- Commit ve isteklerde CI sonuçlarını gösterir
- Projelerini bir panoda tutar: sıradaki adım, notlar ve tahmini çalışma süresi. Hepsi senin klasöründeki Markdown dosyalarında durur
- Türkçe ve İngilizce arayüz, açık ve koyu tema

## Kurulum

Budak'ı [indirme sayfasından](https://mrabdullahsahin.github.io/budak/tr/indir/) al ya da sistemine uygun dosyayı [Releases](https://github.com/mrabdullahsahin/budak/releases) sayfasından seç. Bilgisayarında [Git](https://git-scm.com/downloads) 2.26 veya sonrası kurulu olmalı.

| Sistem | Dosya |
| --- | --- |
| Windows 10 ve 11 | `Budak-Windows.exe` |
| macOS 11 ve sonrası (Intel ve Apple silicon) | `Budak-macOS.dmg` |
| Linux | `Budak-Linux`; `.AppImage`, `.deb` veya `.rpm` |

Paketler henüz ücretli bir sertifikayla imzalı değil, bu yüzden sistem ilk açılışta uyarır:

- **Windows:** *Ek bilgi*, sonra *Yine de çalıştır*.
- **macOS:** Bir kez açmayı dene, sonra *Sistem Ayarları → Gizlilik ve Güvenlik* bölümünde *Yine de Aç* seçeneğine bas.

## Hesap bağlama

Commit graph hesap olmadan da çalışır. Issue ve istekler için *Ayarlar*'dan token ekle:

| Servis | Token |
| --- | --- |
| GitHub | *Issues*, *Pull requests* ve *Contents* (birleştirmek için) yazma, *Actions* ve *Commit statuses* okuma izinli fine-grained token. Budak'taki *Token oluştur* bunları hazır seçer |
| GitLab | `api` yetkili personal access token |

Şirket sunucusu için sunucu adresini kendi adresinle değiştir, örneğin `https://gitlab.example.com`. Sisteminin güvendiği sertifikalar, şirket içi olanlar dahil, kabul edilir.

Token'lar dosyada değil, sistemin parola kasasında durur (Keychain, Credential Manager veya Secret Service) ve yalnızca ait oldukları sunucuya gönderilir. Budak'ın kendi sunucusu yoktur, veri toplamaz. Günde bir kez GitHub'a yeni sürüm olup olmadığını sorar; bunu *Ayarlar*'dan kapatabilirsin.

## Kaynaktan derleme, katkı ve lisans

Derleme adımları [README.md](README.md#build-from-source), katkı kuralları [CONTRIBUTING.md](CONTRIBUTING.md) dosyasında.

Lisans: [PolyForm Shield 1.0.0](LICENSE.md). Özetle: Budak'ı iş dahil her yerde kullan, değiştir, paylaş; ama onu ya da ondan türettiğin bir ürünü Budak'a rakip olarak sunma. Bağlayıcı olan bu özet değil, lisans metnidir. Ad ve logo için [TRADEMARKS.md](TRADEMARKS.md) geçerlidir.
