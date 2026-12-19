//! Languages for the start and sign-in screens. The English text is the key, so adding a
//! word to the app never needs an entry here: a missing translation shows in English.

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Lang {
    #[default]
    English,
    Filipino,
    Spanish,
    Portuguese,
    French,
    German,
    Indonesian,
}

impl Lang {
    pub const ALL: [Lang; 7] = [
        Lang::English,
        Lang::Filipino,
        Lang::Spanish,
        Lang::Portuguese,
        Lang::French,
        Lang::German,
        Lang::Indonesian,
    ];

    /// The language's own name for itself.
    pub fn name(self) -> &'static str {
        match self {
            Lang::English => "English",
            Lang::Filipino => "Filipino",
            Lang::Spanish => "Español",
            Lang::Portuguese => "Português",
            Lang::French => "Français",
            Lang::German => "Deutsch",
            Lang::Indonesian => "Bahasa Indonesia",
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Lang::English => "en",
            Lang::Filipino => "fil",
            Lang::Spanish => "es",
            Lang::Portuguese => "pt",
            Lang::French => "fr",
            Lang::German => "de",
            Lang::Indonesian => "id",
        }
    }

    pub fn from_code(code: &str) -> Lang {
        Lang::ALL.into_iter().find(|l| l.code() == code.trim()).unwrap_or_default()
    }
}

/// Filipino, Spanish, Portuguese, French, German, Indonesian.
type Row = (&'static str, [&'static str; 6]);

const TABLE: &[Row] = &[
    ("New project", ["Bagong proyekto", "Nuevo proyecto", "Novo projeto", "Nouveau projet", "Neues Projekt", "Proyek baru"]),
    ("General", ["Pangkalahatan", "General", "Geral", "Général", "Allgemein", "Umum"]),
    ("One block", ["Isang block", "Un bloque", "Um bloco", "Un bloc", "Ein Block", "Satu blok"]),
    ("Sculpting", ["Pag-sculpt", "Escultura", "Escultura", "Sculpture", "Modellieren", "Memahat"]),
    ("A ball to shape", ["Bolang huhubugin", "Una bola para moldear", "Uma bola para modelar", "Une boule à modeler", "Eine Kugel zum Formen", "Bola untuk dibentuk"]),
    ("Baseplate", ["Baseplate", "Base", "Base", "Base", "Grundplatte", "Pelat dasar"]),
    ("Flat ground", ["Patag na lupa", "Suelo plano", "Chão plano", "Sol plat", "Flacher Boden", "Tanah datar"]),
    ("Empty", ["Walang laman", "Vacío", "Vazio", "Vide", "Leer", "Kosong"]),
    ("Start from nothing", ["Magsimula sa wala", "Empezar desde cero", "Começar do zero", "Partir de rien", "Bei null anfangen", "Mulai dari nol"]),
    ("Open...", ["Buksan...", "Abrir...", "Abrir...", "Ouvrir...", "Öffnen...", "Buka..."]),
    ("Recover Last Session", ["Ibalik ang huling session", "Recuperar la última sesión", "Recuperar a última sessão", "Récupérer la dernière session", "Letzte Sitzung wiederherstellen", "Pulihkan sesi terakhir"]),
    ("Manual", ["Gabay", "Manual", "Manual", "Manuel", "Anleitung", "Panduan"]),
    ("Release Notes", ["Mga tala ng bersyon", "Notas de la versión", "Notas da versão", "Notes de version", "Versionshinweise", "Catatan rilis"]),
    ("Credits", ["Mga kredito", "Créditos", "Créditos", "Crédits", "Danksagungen", "Kredit"]),
    ("Website", ["Website", "Sitio web", "Site", "Site web", "Webseite", "Situs web"]),
    ("Check for updates", ["Tingnan ang mga update", "Buscar actualizaciones", "Verificar atualizações", "Rechercher des mises à jour", "Nach Updates suchen", "Periksa pembaruan"]),
    ("Up to date.", ["Napapanahon na.", "Actualizado.", "Atualizado.", "À jour.", "Aktuell.", "Sudah terbaru."]),
    ("< Back", ["< Bumalik", "< Atrás", "< Voltar", "< Retour", "< Zurück", "< Kembali"]),
    ("3D modeling and animation", ["3D modeling at animation", "Modelado 3D y animación", "Modelagem 3D e animação", "Modélisation 3D et animation", "3D-Modellierung und Animation", "Pemodelan 3D dan animasi"]),
    ("Language", ["Wika", "Idioma", "Idioma", "Langue", "Sprache", "Bahasa"]),
    ("Sign in", ["Mag-sign in", "Iniciar sesión", "Entrar", "Se connecter", "Anmelden", "Masuk"]),
    ("Create account", ["Gumawa ng account", "Crear cuenta", "Criar conta", "Créer un compte", "Konto erstellen", "Buat akun"]),
    ("Username", ["Username", "Nombre de usuario", "Nome de usuário", "Nom d'utilisateur", "Benutzername", "Nama pengguna"]),
    ("Password", ["Password", "Contraseña", "Senha", "Mot de passe", "Passwort", "Kata sandi"]),
    ("8 or more characters", ["8 o higit pang character", "8 o más caracteres", "8 ou mais caracteres", "8 caractères ou plus", "8 oder mehr Zeichen", "8 karakter atau lebih"]),
    ("Sign in with Discord", ["Mag-sign in gamit ang Discord", "Iniciar sesión con Discord", "Entrar com o Discord", "Se connecter avec Discord", "Mit Discord anmelden", "Masuk dengan Discord"]),
    ("Continue as guest", ["Magpatuloy bilang bisita", "Continuar como invitado", "Continuar como convidado", "Continuer en invité", "Als Gast fortfahren", "Lanjut sebagai tamu"]),
    ("Sign out", ["Mag-sign out", "Cerrar sesión", "Sair", "Se déconnecter", "Abmelden", "Keluar"]),
    ("Signed in as", ["Naka-sign in bilang", "Sesión iniciada como", "Conectado como", "Connecté en tant que", "Angemeldet als", "Masuk sebagai"]),
    ("Waiting for Discord...", ["Naghihintay sa Discord...", "Esperando a Discord...", "Aguardando o Discord...", "En attente de Discord...", "Warte auf Discord...", "Menunggu Discord..."]),
    ("Finish in your browser, then come back here.", ["Tapusin sa iyong browser, saka bumalik dito.", "Termina en tu navegador y vuelve aquí.", "Conclua no navegador e volte aqui.", "Terminez dans votre navigateur, puis revenez ici.", "Schließe es im Browser ab und komm dann zurück.", "Selesaikan di browser, lalu kembali ke sini."]),
    ("Settings", ["Mga setting", "Ajustes", "Configurações", "Réglages", "Einstellungen", "Pengaturan"]),
    ("App size", ["Laki ng app", "Tamaño de la app", "Tamanho do app", "Taille de l'app", "App-Größe", "Ukuran aplikasi"]),
    ("Mobile", ["Mobile", "Móvil", "Celular", "Mobile", "Mobil", "Seluler"]),
    ("Desktop", ["Desktop", "Escritorio", "Computador", "Ordinateur", "Desktop", "Desktop"]),
    ("Desktop lays the app out at least 720 dp wide, like a computer. Everything gets smaller.", ["Inilalatag ng Desktop ang app nang hindi bababa sa 720 dp ang lapad, parang computer. Lumiliit ang lahat.", "Escritorio muestra la app con al menos 720 dp de ancho, como en un ordenador. Todo se ve más pequeño.", "Computador mostra o app com pelo menos 720 dp de largura, como num computador. Tudo fica menor.", "Ordinateur affiche l'app sur au moins 720 dp de large, comme sur un ordinateur. Tout devient plus petit.", "Desktop zeigt die App mindestens 720 dp breit an, wie auf einem Computer. Alles wird kleiner.", "Desktop menata aplikasi minimal selebar 720 dp, seperti di komputer. Semua jadi lebih kecil."]),
    ("Cancel", ["Kanselahin", "Cancelar", "Cancelar", "Annuler", "Abbrechen", "Batal"]),
    ("I already have an account", ["Mayroon na akong account", "Ya tengo una cuenta", "Já tenho uma conta", "J'ai déjà un compte", "Ich habe schon ein Konto", "Saya sudah punya akun"]),
    ("Accounts are optional. Guests can use everything on this device.", ["Opsyonal ang mga account. Magagamit ng mga bisita ang lahat sa device na ito.", "Las cuentas son opcionales. Los invitados pueden usar todo en este dispositivo.", "As contas são opcionais. Convidados podem usar tudo neste dispositivo.", "Les comptes sont facultatifs. Les invités peuvent tout utiliser sur cet appareil.", "Konten sind optional. Gäste können auf diesem Gerät alles nutzen.", "Akun bersifat opsional. Tamu bisa memakai semuanya di perangkat ini."]),
];

/// `text` in the chosen language, or as it is (English) when there is no translation.
pub fn tr(lang: Lang, text: &'static str) -> &'static str {
    let Some(slot) = Lang::ALL.iter().position(|l| *l == lang).and_then(|i| i.checked_sub(1)) else {
        return text;
    };
    TABLE.iter().find(|(key, _)| *key == text).map_or(text, |(_, words)| words[slot])
}
