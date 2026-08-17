1. Create Realm "Horserun"
2. Create Client "infer_client" in  Realm "Horserun"
   a. Enable Client authentication
   b. Add Valid redirect URI
       https://horserun.upcraftsolutions.com/*
       http://<localhost>:1250/*
       http://<localhost>:81/*
       http://<localhost>:4000/*
   c. Add web origins
       https://horserun.upcraftsolutions.com
       http://<localhost>:1250
       http://<localhost>:81
       http://<localhost>:4000
    d. Enable "Direct Access Grants Enabled"
3. Update KEYCLOAK_CLIENT_SECRET in docker-compose_blob.yml
4. Update the KEYCLOAK_URL with local address


curl -X POST "http://192.168.0.22:1260/authn/realms/horserun/protocol/openid-connect/token" \
     -H "Content-Type: application/x-www-form-urlencoded" \
     -d "client_id=infer_client" \
     -d "client_secret=M2Dse5531tdtyipZdGizLEeoOVgziQRX" \
     -d "username=testuser1" \
     -d "password=test" \
     -d "grant_type=password"

