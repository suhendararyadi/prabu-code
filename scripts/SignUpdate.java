import java.io.File;
import java.math.BigInteger;
import java.nio.charset.StandardCharsets;
import java.security.GeneralSecurityException;
import java.security.KeyStore;
import java.security.PrivateKey;
import java.security.Signature;
import java.security.UnrecoverableKeyException;
import java.security.cert.Certificate;
import java.security.interfaces.RSAPublicKey;

/**
 * Signs a web update with the key of the APK, so that an installed app only takes updates from whoever made the app.
 *
 *   java scripts/SignUpdate.java <version> <min_app_version> <bundle_sha256>   prints the signature
 *   java scripts/SignUpdate.java --public-key                                  prints the key as PrabuService passes it on
 *
 * Reads the same PRABU_KEY* variables as build-apk.sh, but all of them must be set.
 */
public final class SignUpdate {
    public static void main(String[] args) throws Exception {
        char[] storePass = env("PRABU_KEYSTORE_PASS").toCharArray();
        char[] keyPass = env("PRABU_KEY_PASS").toCharArray();
        String alias = env("PRABU_KEY_ALIAS");
        KeyStore store = KeyStore.getInstance(new File(env("PRABU_KEYSTORE")), storePass);
        Certificate certificate = store.getCertificate(alias);
        if (certificate == null) throw new GeneralSecurityException("no key named by PRABU_KEY_ALIAS in the keystore");

        if (args.length == 1 && args[0].equals("--public-key")) {
            RSAPublicKey key = (RSAPublicKey) certificate.getPublicKey();
            System.out.println(key.getModulus().toString(16) + ":" + key.getPublicExponent().toString(16));
            return;
        }
        if (args.length != 3) throw new IllegalArgumentException("expected <version> <min_app_version> <bundle_sha256>");

        // Must match `signed_text` in crates/prabu-daemon/src/ota.rs.
        byte[] text = ("prabu-web-update-v1\nversion=" + args[0] + "\nmin_app_version=" + args[1]
                + "\nsha256=" + args[2] + "\n").getBytes(StandardCharsets.UTF_8);
        Signature signer = Signature.getInstance("SHA256withRSA");
        signer.initSign(privateKey(store, alias, keyPass, storePass));
        signer.update(text);
        byte[] signature = signer.sign();

        Signature check = Signature.getInstance("SHA256withRSA");
        check.initVerify(certificate);
        check.update(text);
        if (!check.verify(signature)) throw new GeneralSecurityException("the key does not belong to the certificate");
        System.out.println(String.format("%0" + signature.length * 2 + "x", new BigInteger(1, signature)));
    }

    /** In PKCS12 stores the key has the password of the store. */
    private static PrivateKey privateKey(KeyStore store, String alias, char[] keyPass, char[] storePass) throws Exception {
        try {
            return (PrivateKey) store.getKey(alias, keyPass);
        } catch (UnrecoverableKeyException e) {
            return (PrivateKey) store.getKey(alias, storePass);
        }
    }

    private static String env(String name) {
        String value = System.getenv(name);
        if (value == null || value.isEmpty()) throw new IllegalArgumentException(name + " is not set");
        return value;
    }
}
