import os
os.environ['SKIP_RETURN']='1'
os.environ['SHELTER']='1'
os.environ['QUICK']='1'
from weather import weather_match
weather_match('Turn-Based','Skyforge Aqueducts')
