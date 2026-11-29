package dev.yoloforge.mobile;

import java.net.InetAddress;
import java.net.Proxy;
import java.net.ProxySelector;
import java.net.URI;

final class FactoryRoute {
    private FactoryRoute(){}
    static boolean internet(String endpoint){
        try{
            URI uri=new URI(endpoint);
            ProxySelector selector=ProxySelector.getDefault();
            if(selector!=null&&selector.select(uri).stream().anyMatch(p->p.type()!=Proxy.Type.DIRECT))return false;
            return allPublic(InetAddress.getAllByName(uri.getHost()));
        }catch(Exception unknown){return false;}
    }
    static boolean allPublic(InetAddress... addresses){
        if(addresses.length==0)return false;
        for(InetAddress address:addresses)if(!publicAddress(address))return false;
        return true;
    }
    static boolean publicAddress(InetAddress address){
        byte[] bytes=address.getAddress();
        int a=bytes[0]&255,b=bytes[1]&255,c=bytes[2]&255;
        if(bytes.length==4)return !(a==0||a==10||a==127||a>=224||a==100&&b>=64&&b<=127
            ||a==169&&b==254||a==172&&b>=16&&b<=31||a==192&&(b==168||b==0&&c==2||b==88&&c==99)
            ||a==198&&(b==18||b==19||b==51&&c==100)||a==203&&b==0&&c==113);
        int first=(a<<8)|b, second=(c<<8)|(bytes[3]&255);
        return first>=0x2000&&first<=0x3fff&&!(first==0x2001&&(second<=0x01ff||second==0x0db8))
            &&!(first==0x3fff&&second<0x1000);
    }
}
