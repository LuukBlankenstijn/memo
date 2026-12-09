package nl.luukblankenstijn.memo

import android.content.Context
import android.security.KeyChain
import java.net.Socket
import java.net.URL
import java.security.Principal
import java.security.PrivateKey
import java.security.cert.X509Certificate
import javax.net.ssl.HttpsURLConnection
import javax.net.ssl.SSLContext
import javax.net.ssl.SSLEngine
import javax.net.ssl.X509ExtendedKeyManager
import memo.ffi.HttpMethod
import memo.ffi.HttpReply
import memo.ffi.RegistryTransport
import memo.ffi.SyncException

private class KeyChainKeyManager(
    private val alias: String,
    private val key: PrivateKey,
    private val chain: Array<X509Certificate>,
) : X509ExtendedKeyManager() {
    override fun chooseClientAlias(keyType: Array<out String>?, issuers: Array<out Principal>?, socket: Socket?) = alias
    override fun chooseEngineClientAlias(keyType: Array<out String>?, issuers: Array<out Principal>?, engine: SSLEngine?) = alias
    override fun getCertificateChain(alias: String?) = chain
    override fun getPrivateKey(alias: String?) = key
    override fun getClientAliases(keyType: String?, issuers: Array<out Principal>?) = arrayOf(alias)
    override fun getServerAliases(keyType: String?, issuers: Array<out Principal>?): Array<String>? = null
    override fun chooseServerAlias(keyType: String?, issuers: Array<out Principal>?, socket: Socket?): String? = null
}

class KeyChainTransport(
    private val context: Context,
    private val baseUrl: String,
    private val alias: String,
) : RegistryTransport {
    override fun send(method: HttpMethod, path: String, body: String?): HttpReply {
        val key = KeyChain.getPrivateKey(context, alias)
            ?: throw SyncException.Failed("The certificate \"$alias\" is not available")
        val chain = KeyChain.getCertificateChain(context, alias)
            ?: throw SyncException.Failed("The certificate \"$alias\" has no chain")
        val tls = SSLContext.getInstance("TLS").apply { init(arrayOf(KeyChainKeyManager(alias, key, chain)), null, null) }
        val connection = (URL(baseUrl.trimEnd('/') + path).openConnection() as HttpsURLConnection).apply {
            sslSocketFactory = tls.socketFactory
            connectTimeout = 15000
            readTimeout = 20000
            requestMethod = when (method) {
                HttpMethod.GET -> "GET"
                HttpMethod.PUT -> "PUT"
                HttpMethod.DELETE -> "DELETE"
            }
        }
        try {
            if (body != null) {
                connection.doOutput = true
                connection.setRequestProperty("Content-Type", "application/json")
                connection.outputStream.use { it.write(body.toByteArray()) }
            }
            val status = connection.responseCode
            val stream = if (status >= 400) connection.errorStream else connection.inputStream
            return HttpReply(status.toUShort(), stream?.use { it.reader().readText() }.orEmpty())
        } catch (failure: java.io.IOException) {
            throw SyncException.Failed(failure.message ?: failure.toString())
        } finally {
            connection.disconnect()
        }
    }
}
