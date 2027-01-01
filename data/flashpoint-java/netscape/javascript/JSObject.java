// The web page a Java game believes it's in. Browsers' Java came with this class; the Java in
// Flashpoint for Linux has none, and a game that names it doesn't start. This page has nothing
// but a cookie, where games keep their progress: a file in Flashpoint's folder holds it.
//
// Built with run/flashpoint-java.sh into data/flashpoint-java.jar.
package netscape.javascript;

import java.applet.Applet;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.security.AccessController;
import java.security.PrivilegedAction;
import java.util.Date;
import java.util.Properties;
import java.util.TreeSet;

public class JSObject {
    private final String site;

    private JSObject(String site) {
        this.site = site;
    }

    public static JSObject getWindow(Applet game) {
        return new JSObject(game.getDocumentBase().getHost() + "/");
    }

    public Object getMember(String name) {
        if (name.equals("cookie")) {
            return cookies(null, null);
        }
        return name.equals("document") || name.equals("window") ? this : null;
    }

    public void setMember(String name, Object value) {
        if (!name.equals("cookie")) {
            return;
        }
        String[] parts = String.valueOf(value).split(";");
        int equals = parts[0].indexOf('=');
        if (equals < 1) {
            return;
        }
        boolean gone = false;
        for (String part : parts) {
            part = part.trim();
            if (part.toLowerCase().startsWith("expires=")) {
                try {
                    // A date long past is how a page deletes one. A later one is no longer
                    // meant: the game wasn't to be played this long.
                    gone = Date.parse(part.substring(8).replace('-', ' ')) < Date.UTC(95, 0, 1, 0, 0, 0);
                } catch (IllegalArgumentException e) {
                    // Kept.
                }
            }
        }
        cookies(parts[0].substring(0, equals).trim(), gone ? "" : parts[0].substring(equals + 1).trim());
    }

    public void removeMember(String name) {
    }

    public Object getSlot(int index) {
        return null;
    }

    public void setSlot(int index, Object value) {
    }

    public Object call(String method, Object[] args) {
        return null;
    }

    public Object eval(String script) {
        return null;
    }

    /** The site's cookies as a page sees them, after setting one (to nothing: removing it). */
    private String cookies(final String name, final String value) {
        // Games may not touch files; this may.
        return AccessController.doPrivileged(new PrivilegedAction<String>() {
            public String run() {
                synchronized (JSObject.class) {
                    File file = new File(System.getProperty("java.home"), "../../lobby-java-cookies.properties");
                    Properties all = new Properties();
                    try (InputStream in = new FileInputStream(file)) {
                        all.load(in);
                    } catch (IOException e) {
                        // None yet.
                    }
                    if (name != null) {
                        if (value.isEmpty()) {
                            all.remove(site + name);
                        } else {
                            all.setProperty(site + name, value);
                        }
                        File whole = new File(file.getPath() + ".new");
                        try {
                            try (OutputStream out = new FileOutputStream(whole)) {
                                all.store(out, "What Java games saved, kept by Lobby");
                            }
                            whole.renameTo(file);
                        } catch (IOException e) {
                            System.err.println("lobby: " + e);
                        }
                    }
                    StringBuilder text = new StringBuilder();
                    for (String key : new TreeSet<String>(all.stringPropertyNames())) {
                        if (key.startsWith(site)) {
                            text.append(text.length() == 0 ? "" : "; ").append(key.substring(site.length())).append('=').append(all.getProperty(key));
                        }
                    }
                    return text.toString();
                }
            }
        });
    }
}
